//! The quote boundary (#11800): where the own text ends and the quote of a
//! reply or forward begins.
//!
//! Sending puts the HTML signature exactly there
//! (`mail_core::compose::koerper_formatiert`, split at
//! `Schreibdokument::zitat_beginn`). The editor draws it at the same place,
//! so what one sees is what goes out — before, the signature stood under the
//! whole quote in the compose form and went out above it.
//!
//! The host hangs a view into that place (the boundary slot: the signature).
//! Below it the editor draws "•••" to fold the quote away, as Gmail does
//! with "trimmed content". A folded quote still goes out; it is only not
//! drawn. A caret that moves into it unfolds it.

use gpui_kit::component::ActiveTheme;
use gpui_kit::component::h_flex;
use gpui_kit::*;
use mail_core::ComposeDocument;

use super::ComposeField;

/// One child of the editor's column, top to bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    /// A block of the document, by its number.
    Block(usize),
    /// What the host shows at the boundary.
    Slot,
    /// The control that folds the quote.
    Fold,
}

/// Where the quote begins; without a quote the length of the document.
pub(crate) fn quote_boundary(document: &ComposeDocument) -> usize {
    document.quote_start().min(document.blocks.len())
}

/// The order in which the editor draws the document: the own text, then
/// the slot (if the host set one), then — if there is a quote — the fold
/// control and, unless folded, the quote. The same split as sending.
pub(crate) fn order(document: &ComposeDocument, with_slot: bool, folded: bool) -> Vec<Part> {
    let boundary = quote_boundary(document);
    let length = document.blocks.len();
    let mut parts: Vec<Part> = (0..boundary).map(Part::Block).collect();
    if with_slot {
        parts.push(Part::Slot);
    }
    if boundary < length {
        parts.push(Part::Fold);
        if !folded {
            parts.extend((boundary..length).map(Part::Block));
        }
    }
    parts
}

impl ComposeField {
    /// The view shown at the quote boundary, `None` for none (settings).
    pub(crate) fn set_boundary_slot(&mut self, slot: Option<AnyView>, cx: &mut Context<Self>) {
        self.boundary_slot = slot;
        cx.notify();
    }

    pub(crate) fn fold_quote(&mut self, folded: bool, cx: &mut Context<Self>) {
        self.quote_folded = folded;
        cx.notify();
    }

    /// A caret or selection end in the folded quote unfolds it: one may
    /// not type where one cannot see (arrow keys, Ctrl+End, select all).
    pub(super) fn unfold_for(&mut self, block: usize) {
        if self.quote_folded && block >= quote_boundary(&self.document) {
            self.quote_folded = false;
        }
    }

    /// The children of the column in drawing order, from the rows of the
    /// blocks (`lines`, one per block). Also gives the positions of the
    /// extra children, so the geometry can drop them again and stay one
    /// row per block.
    pub(super) fn arrange(
        &self,
        mut lines: Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> (Vec<AnyElement>, Vec<usize>) {
        let parts = order(
            &self.document,
            self.boundary_slot.is_some(),
            self.quote_folded,
        );
        let mut lines: Vec<Option<AnyElement>> = lines.drain(..).map(Some).collect();
        let mut children = Vec::with_capacity(parts.len());
        let mut extra = Vec::new();
        for part in parts {
            match part {
                Part::Block(index) => {
                    if let Some(line) = lines.get_mut(index).and_then(Option::take) {
                        children.push(line);
                    }
                }
                Part::Slot => {
                    if let Some(slot) = &self.boundary_slot {
                        extra.push(children.len());
                        children.push(div().w_full().py_2().child(slot.clone()).into_any_element());
                    }
                }
                Part::Fold => {
                    extra.push(children.len());
                    children.push(self.fold_control(cx));
                }
            }
        }
        (children, extra)
    }

    fn fold_control(&self, cx: &mut Context<Self>) -> AnyElement {
        let closed = self.quote_folded;
        h_flex()
            .id("zitat-falten")
            .py_1()
            .gap_2()
            .items_center()
            .cursor_pointer()
            .child(
                div()
                    .px_2()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().secondary)
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("•••"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(if closed {
                        "Zitierte Nachricht anzeigen"
                    } else {
                        "Zitat einklappen"
                    }),
            )
            // Not a click on the text: the caret stays where it is.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(|field, _, _, cx| {
                field.quote_folded = !field.quote_folded;
                cx.notify();
            }))
            .into_any_element()
    }
}

/// Drops the extra children from the measured rows, so `lines[n]` is
/// block `n` again.
pub(super) fn rows_only(mut bounds: Vec<Bounds<Pixels>>, extra: &[usize]) -> Vec<Bounds<Pixels>> {
    for position in extra.iter().rev() {
        if *position < bounds.len() {
            bounds.remove(*position);
        }
    }
    bounds
}

#[cfg(test)]
mod tests {
    // `gpui_kit::*` brings its own `test` macro; this is the ordinary one.
    use core::prelude::v1::test;

    use mail_core::compose_document::{ComposeBlock, Run, new_document, quote_document};

    use super::*;

    const OWN: &str = "Eigener Text 11800";
    const SIGNATURE: &str = "Signaturzeile 11800";
    const QUOTE: &str = "Zitatzeile 11800";
    const INTRO: &str = "Am 23.12.2026 um 03:35 schrieb Anna Berger <anna.berger@localhost>:";

    /// A reply as the compose form opens it, with one own line typed.
    fn reply() -> ComposeDocument {
        let mut document = quote_document(
            true,
            None,
            INTRO.to_owned(),
            ComposeDocument::from_plain_text(&format!("Hallo,\n\n{QUOTE}\n\nViele Grüße")),
        );
        document.blocks[0] = ComposeBlock::paragraph(vec![Run::text(OWN)]);
        document
    }

    /// The editor's order as text: blocks by their text, the slot as the
    /// signature it shows.
    fn as_text(document: &ComposeDocument, parts: &[Part]) -> Vec<String> {
        parts
            .iter()
            .filter_map(|part| match part {
                Part::Block(index) => Some(document.blocks[*index].text()),
                Part::Slot => Some(SIGNATURE.to_owned()),
                Part::Fold => None,
            })
            .collect()
    }

    /// Where each of the three markers stands in a sequence of text.
    fn positions(text: &[String]) -> [usize; 3] {
        let find = |pattern: &str| {
            text.iter()
                .position(|line| line.contains(pattern))
                .unwrap_or_else(|| panic!("{pattern} fehlt in {text:?}"))
        };
        [find(OWN), find(SIGNATURE), find(QUOTE)]
    }

    #[test]
    fn a_reply_draws_own_text_then_signature_then_quote() {
        let document = reply();
        let parts = order(&document, true, false);
        let boundary = quote_boundary(&document);
        assert!(boundary > 0 && boundary < document.blocks.len());
        let slot = parts.iter().position(|t| *t == Part::Slot).expect("Platz");
        // Everything above the slot is own text, everything below the
        // fold is the quote — the split of `koerper_formatiert`.
        for (position, part) in parts.iter().enumerate() {
            if let Part::Block(index) = part {
                assert_eq!(position < slot, *index < boundary, "{parts:?}");
            }
        }
        assert_eq!(parts[slot + 1], Part::Fold);
        // The quote starts with its introduction, as in the sent mail.
        assert_eq!(parts[slot + 2], Part::Block(boundary));
        assert_eq!(document.blocks[boundary].text(), INTRO);
        let [own, signature, quote] = positions(&as_text(&document, &parts));
        assert!(own < signature && signature < quote);
    }

    #[test]
    fn a_folded_quote_is_not_drawn_and_stays_in_the_document() {
        let document = reply();
        let boundary = quote_boundary(&document);
        let parts = order(&document, true, true);
        assert_eq!(parts.last(), Some(&Part::Fold));
        assert!(
            parts
                .iter()
                .all(|t| !matches!(t, Part::Block(n) if *n >= boundary))
        );
        // Nothing is taken out of what is sent.
        assert!(document.as_text().contains(QUOTE));
    }

    #[test]
    fn a_new_mail_has_the_signature_at_the_end_and_nothing_to_fold() {
        let document = new_document(None);
        assert_eq!(
            order(&document, true, true),
            vec![Part::Block(0), Part::Slot]
        );
        // Without a slot (the signature editor in the settings) only text.
        assert_eq!(order(&document, false, false), vec![Part::Block(0)]);
    }

    #[test]
    fn a_forward_puts_the_signature_above_the_forwarded_header() {
        let document = quote_document(
            false,
            None,
            "---------- Weitergeleitete Nachricht ----------\nVon: Anna Berger".to_owned(),
            ComposeDocument::from_plain_text(QUOTE),
        );
        let boundary = quote_boundary(&document);
        assert!(
            document.blocks[boundary]
                .text()
                .contains("Weitergeleitete Nachricht")
        );
        let parts = order(&document, true, false);
        let slot = parts.iter().position(|t| *t == Part::Slot).expect("Platz");
        assert_eq!(parts[slot + 2], Part::Block(boundary));
    }

    #[test]
    fn the_measured_rows_lose_the_extra_children() {
        let line = |y: f32| Bounds::new(point(px(0.0), px(y)), size(px(10.0), px(10.0)));
        // Two blocks, slot, fold, one block.
        let measured = vec![line(0.0), line(10.0), line(20.0), line(30.0), line(40.0)];
        assert_eq!(
            rows_only(measured, &[2, 3]),
            vec![line(0.0), line(10.0), line(40.0)]
        );
    }

    /// The keeper's check (#11800): the order the editor shows is the
    /// order in the mail that arrives. Sends to the own GreenMail user
    /// `schreibfenster` (created on first delivery, password = address).
    ///
    /// ```sh
    /// cargo test -p rustymail-desktop --features test-support -- --ignored \
    ///     the_editor_order_is_the_order_of_the_sent_mail
    /// ```
    #[cfg(feature = "test-support")]
    #[test]
    #[ignore = "braucht GreenMail mit dem Benutzer schreibfenster"]
    fn the_editor_order_is_the_order_of_the_sent_mail() {
        use std::sync::Arc;

        use mail_core::{
            AuthMethod, Body, ComposeKind, ConnectionSettings, DraftContent, FolderRole,
            MailProtocol, NewAccount, TlsMode,
        };

        use crate::account_setup::tests::{Disposable, PocketKeyring, core};

        const ADDRESS: &str = "schreibfenster@localhost";
        let dir = Disposable::new("reihenfolge");
        let core = core(&dir, Arc::new(PocketKeyring::default()));
        let runtime = tokio::runtime::Runtime::new().expect("Laufzeit");
        let document = reply();
        let in_editor = positions(&as_text(&document, &order(&document, true, false)));

        let html = runtime.block_on(async {
            let account_id = core
                .create_account(NewAccount {
                    label: "GreenMail".into(),
                    address: ADDRESS.into(),
                    sender_name: Some("Test Benutzer".into()),
                    protocol: MailProtocol::Imap,
                    connection: ConnectionSettings {
                        host: "localhost".into(),
                        port: 3993,
                        username: ADDRESS.into(),
                        tls_mode: TlsMode::Tls,
                        jmap_session: None,
                        auth_method: AuthMethod::Password,
                        provider: None,
                        smtp_host: Some("localhost".into()),
                        smtp_port: Some(3465),
                    },
                    secret: ADDRESS.into(),
                })
                .await
                .expect("Konto");
            core.set_html_signature(account_id.clone(), format!("<p><b>{SIGNATURE}</b></p>"))
                .await
                .expect("Signatur");
            let time = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("Uhr")
                .as_millis();
            let subject = format!("Reihenfolge {time}");
            let id = format!("reihenfolge-{time}");
            core.save_draft(
                id.clone(),
                1,
                DraftContent {
                    account_id: account_id.clone(),
                    kind: ComposeKind::New,
                    reference_local_id: None,
                    to: ADDRESS.into(),
                    cc: String::new(),
                    bcc: String::new(),
                    subject: subject.clone(),
                    text: document.as_text(),
                    with_signature: true,
                    document: Some(document.clone()),
                },
            )
            .await
            .expect("Entwurf");
            core.send_draft(id).await.expect("senden");

            let inbox = core
                .folders(account_id)
                .await
                .expect("Ordner")
                .into_iter()
                .find(|folder| folder.role == FolderRole::Inbox)
                .expect("Eingang")
                .id;
            for _ in 0..40 {
                core.sync(inbox.clone()).await.expect("abgleichen");
                let line = core
                    .threads(inbox.clone(), None, 50)
                    .await
                    .expect("Gespräche")
                    .rows
                    .into_iter()
                    .find(|line| line.subject == subject);
                if let Some(line) = line {
                    let messages = core
                        .thread(inbox.clone(), line.thread_id)
                        .await
                        .expect("Gespräch");
                    if let Some(Body::Html { html, .. }) =
                        messages.into_iter().map(|n| n.body).next()
                    {
                        return html;
                    }
                }
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
            panic!("die Mail kam nicht an");
        });

        let find = |pattern: &str| {
            html.find(pattern)
                .unwrap_or_else(|| panic!("{pattern}: {html}"))
        };
        let arrived = [find(OWN), find(SIGNATURE), find(QUOTE)];
        let rank = |positions: [usize; 3]| {
            let mut rank = [0, 1, 2];
            rank.sort_by_key(|i| positions[*i]);
            rank
        };
        assert_eq!(rank(in_editor), rank(arrived), "{html}");
        assert_eq!(rank(arrived), [0, 1, 2], "{html}");
    }
}
