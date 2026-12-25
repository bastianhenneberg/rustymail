//! The X11 way: an invisible window owns the selection `CLIPBOARD` and
//! answers whoever asks for it (ICCCM, section 2). GPUI does the same with a
//! window of its own, but offers only `UTF8_STRING`.

use x11rb::COPY_DEPTH_FROM_PARENT;
use x11rb::connection::{Connection as _, RequestConnection as _};
use x11rb::errors::ReplyOrIdError;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, PropMode,
    SELECTION_NOTIFY_EVENT, SelectionNotifyEvent, SelectionRequestEvent, Timestamp, Window,
    WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use super::{Offers, Serve};

/// Room for the head of the request that carries an answer.
const REQUEST_HEAD: usize = 64;

/// The names of the selection and of what it can be asked for.
struct Atoms {
    clipboard: Atom,
    targets: Atom,
    timestamp: Atom,
    /// One per offer, in the same order.
    offers: Vec<Atom>,
}

/// What a request gets.
#[derive(Debug, PartialEq, Eq)]
enum Answer<'a> {
    /// The list of everything it can ask for.
    Targets(Vec<Atom>),
    /// Since when the selection is ours.
    Timestamp(Timestamp),
    Bytes(&'a [u8]),
}

impl Atoms {
    fn answer<'a>(&self, target: Atom, since: Timestamp, offers: &'a Offers) -> Option<Answer<'a>> {
        if target == self.targets {
            let mut all = vec![self.targets, self.timestamp];
            all.extend(&self.offers);
            return Some(Answer::Targets(all));
        }
        if target == self.timestamp {
            return Some(Answer::Timestamp(since));
        }
        let place = self.offers.iter().position(|own| *own == target)?;
        Some(Answer::Bytes(&offers[place].1))
    }
}

struct Selection {
    connection: RustConnection,
    window: Window,
    atoms: Atoms,
    since: Timestamp,
    offers: Offers,
}

/// Makes the entry the content of `CLIPBOARD`. `None` without an X server.
pub(super) fn take(offers: &Offers) -> Option<Serve> {
    std::env::var_os("DISPLAY")?;
    let (connection, screen) = match RustConnection::connect(None) {
        Ok(connected) => connected,
        Err(error) => {
            tracing::debug!(%error, "no connection to the X server");
            return None;
        }
    };
    match Selection::own(connection, screen, offers) {
        Ok(Some(selection)) => Some(Box::new(move || selection.serve())),
        Ok(None) => None,
        Err(error) => {
            tracing::debug!(%error, "the X server refused the clipboard");
            None
        }
    }
}

impl Selection {
    fn own(
        connection: RustConnection,
        screen: usize,
        offers: &Offers,
    ) -> Result<Option<Self>, ReplyOrIdError> {
        // An answer has to fit into one request (16 MB on today's servers).
        // Sending more in pieces (INCR) is not worth it for selected text.
        let room = connection
            .maximum_request_bytes()
            .saturating_sub(REQUEST_HEAD);
        if offers.iter().any(|(_, bytes)| bytes.len() > room) {
            return Ok(None);
        }

        let window = connection.generate_id()?;
        let root = connection.setup().roots[screen].root;
        connection.create_window(
            COPY_DEPTH_FROM_PARENT,
            window,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_OUTPUT,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )?;

        let atom = |name: &str| -> Result<Atom, ReplyOrIdError> {
            Ok(connection
                .intern_atom(false, name.as_bytes())?
                .reply()?
                .atom)
        };
        let atoms = Atoms {
            clipboard: atom("CLIPBOARD")?,
            targets: atom("TARGETS")?,
            timestamp: atom("TIMESTAMP")?,
            offers: offers
                .iter()
                .map(|(mime_type, _)| atom(mime_type))
                .collect::<Result<_, _>>()?,
        };

        // The server's time, as ICCCM asks for: from the notice of a change
        // that changes nothing.
        connection.change_property8(
            PropMode::APPEND,
            window,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            &[],
        )?;
        connection.flush()?;
        let since = loop {
            if let Event::PropertyNotify(notice) = connection.wait_for_event()? {
                break notice.time;
            }
        };

        connection.set_selection_owner(window, atoms.clipboard, since)?;
        let owner = connection.get_selection_owner(atoms.clipboard)?.reply()?;
        Ok((owner.owner == window).then(|| Selection {
            connection,
            window,
            atoms,
            since,
            offers: offers.clone(),
        }))
    }

    /// Until another program copies something, or the X server goes away.
    fn serve(self) {
        loop {
            let done = match self.connection.wait_for_event() {
                Ok(Event::SelectionRequest(request)) => self.reply(&request),
                Ok(Event::SelectionClear(clear)) if clear.owner == self.window => return,
                // Also errors: a program may close its window before it has
                // read the answer.
                Ok(_) => Ok(()),
                Err(error) => Err(error),
            };
            if let Err(error) = done {
                tracing::debug!(%error, "clipboard connection ended");
                return;
            }
        }
    }

    fn reply(&self, request: &SelectionRequestEvent) -> Result<(), x11rb::errors::ConnectionError> {
        // Old programs name no property; then the target is its name.
        let property = if request.property == x11rb::NONE {
            request.target
        } else {
            request.property
        };
        let answer = self.atoms.answer(request.target, self.since, &self.offers);
        let window = request.requestor;
        match &answer {
            Some(Answer::Targets(targets)) => {
                self.connection.change_property32(
                    PropMode::REPLACE,
                    window,
                    property,
                    AtomEnum::ATOM,
                    targets,
                )?;
            }
            Some(Answer::Timestamp(since)) => {
                self.connection.change_property32(
                    PropMode::REPLACE,
                    window,
                    property,
                    AtomEnum::INTEGER,
                    &[*since],
                )?;
            }
            Some(Answer::Bytes(bytes)) => {
                self.connection.change_property8(
                    PropMode::REPLACE,
                    window,
                    property,
                    request.target,
                    bytes,
                )?;
            }
            None => {}
        }
        let notice = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: request.time,
            requestor: window,
            selection: request.selection,
            target: request.target,
            // Without a property: there is nothing of this kind.
            property: if answer.is_some() {
                property
            } else {
                x11rb::NONE
            },
        };
        self.connection
            .send_event(false, window, EventMask::NO_EVENT, notice)?;
        self.connection.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// #11988: an X11 program sees HTML and text in the list, gets each one's
    /// bytes, and nothing for what is not there.
    #[test]
    fn x11_requests_get_html_and_text() {
        let offers: Offers = Arc::new(vec![
            ("text/html", b"<b>x</b>".to_vec()),
            ("UTF8_STRING", b"x".to_vec()),
        ]);
        let atoms = Atoms {
            clipboard: 100,
            targets: 101,
            timestamp: 102,
            offers: vec![103, 104],
        };
        assert_eq!(
            atoms.answer(101, 7, &offers),
            Some(Answer::Targets(vec![101, 102, 103, 104]))
        );
        assert_eq!(atoms.answer(102, 7, &offers), Some(Answer::Timestamp(7)));
        assert_eq!(
            atoms.answer(103, 7, &offers),
            Some(Answer::Bytes(b"<b>x</b>"))
        );
        assert_eq!(atoms.answer(104, 7, &offers), Some(Answer::Bytes(b"x")));
        assert_eq!(atoms.answer(105, 7, &offers), None);
    }
}
