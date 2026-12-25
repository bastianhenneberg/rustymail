//! Wayland's data-control protocol, in both editions. `wl-copy` works the
//! same way: a source with every MIME type becomes the selection of the
//! seat, without a window and without the focus.

use std::io::Write as _;

use wayland_client::globals::{Global, GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, event_created_child};
use wayland_protocols::ext::data_control::v1::client as ext;
use wayland_protocols_wlr::data_control::v1::client as wlr;

use ext::ext_data_control_manager_v1::ExtDataControlManagerV1;
use wlr::zwlr_data_control_manager_v1::ZwlrDataControlManagerV1;

use super::{Offers, Way, Wayland};

/// Mutter's own protocol for GTK. No other compositor has it, and it says
/// more reliably than `XDG_CURRENT_DESKTOP` whom this connection talks to.
const MUTTER: &str = "gtk_shell1";

/// Which way a compositor with these protocols allows.
fn way<'a>(interfaces: impl IntoIterator<Item = &'a str>) -> Option<Way> {
    let mut best = None;
    for interface in interfaces {
        if interface == ExtDataControlManagerV1::interface().name {
            return Some(Way::ExtDataControl);
        } else if interface == ZwlrDataControlManagerV1::interface().name {
            best = Some(Way::WlrDataControl);
        } else if interface == MUTTER {
            best = best.or(Some(Way::X11));
        }
    }
    best
}

struct State {
    offers: Offers,
    cancelled: bool,
}

/// Connects, finds the protocol and the seat, and makes the source the
/// clipboard's content.
pub(super) fn take(offers: &Offers) -> Wayland {
    if std::env::var_os("WAYLAND_DISPLAY").is_none() {
        return Wayland::TryX11;
    }
    // GPUI, too, goes to X11 if it cannot connect.
    let Ok(connection) = Connection::connect_to_env() else {
        return Wayland::TryX11;
    };
    let Ok((globals, mut queue)) = registry_queue_init::<State>(&connection) else {
        return Wayland::Impossible;
    };
    let interfaces: Vec<Global> = globals.contents().clone_list();
    let way = match way(interfaces.iter().map(|global| global.interface.as_str())) {
        Some(Way::X11) => return Wayland::TryX11,
        Some(way) => way,
        None => return Wayland::Impossible,
    };
    let handle = queue.handle();
    let mut state = State {
        offers: offers.clone(),
        cancelled: false,
    };
    let taken = (|| {
        let seat: wl_seat::WlSeat = globals.bind(&handle, 1..=1, ()).ok()?;
        match way {
            Way::ExtDataControl => {
                let manager: ExtDataControlManagerV1 = globals.bind(&handle, 1..=1, ()).ok()?;
                let source = manager.create_data_source(&handle, ());
                for (mime_type, _) in offers.iter() {
                    source.offer((*mime_type).to_owned());
                }
                let device = manager.get_data_device(&seat, &handle, ());
                device.set_selection(Some(&source));
            }
            _ => {
                let manager: ZwlrDataControlManagerV1 = globals.bind(&handle, 1..=2, ()).ok()?;
                let source = manager.create_data_source(&handle, ());
                for (mime_type, _) in offers.iter() {
                    source.offer((*mime_type).to_owned());
                }
                let device = manager.get_data_device(&seat, &handle, ());
                device.set_selection(Some(&source));
            }
        }
        queue.roundtrip(&mut state).ok()?;
        (!state.cancelled).then_some(())
    })();
    match taken {
        Some(()) => Wayland::Taken(way, Box::new(move || serve(queue, state))),
        None => Wayland::Impossible,
    }
}

fn serve(mut queue: EventQueue<State>, mut state: State) {
    while !state.cancelled {
        if let Err(error) = queue.blocking_dispatch(&mut state) {
            tracing::debug!(%error, "clipboard connection ended");
            return;
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

/// Interfaces whose events say nothing of interest here.
macro_rules! ignore_events {
    ($($proxy:ty),+ $(,)?) => {$(
        impl Dispatch<$proxy, ()> for State {
            fn event(
                _: &mut Self,
                _: &$proxy,
                _: <$proxy as Proxy>::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        }
    )+};
}

ignore_events!(
    wl_seat::WlSeat,
    ExtDataControlManagerV1,
    ext::ext_data_control_offer_v1::ExtDataControlOfferV1,
    ZwlrDataControlManagerV1,
    wlr::zwlr_data_control_offer_v1::ZwlrDataControlOfferV1,
);

/// Source and device of one edition. Both editions have the same events
/// under different type names.
macro_rules! data_control {
    ($source_module:path, $source:ident, $device_module:path, $device:ident, $offer:ty) => {
        const _: () = {
            use $device_module as device_module;
            use $source_module as source_module;

            impl Dispatch<source_module::$source, ()> for State {
                fn event(
                    state: &mut Self,
                    source: &source_module::$source,
                    event: source_module::Event,
                    _: &(),
                    _: &Connection,
                    _: &QueueHandle<Self>,
                ) {
                    match event {
                        source_module::Event::Send { mime_type, fd } => {
                            let mut offers = state.offers.iter();
                            let Some((_, bytes)) = offers.find(|(own, _)| *own == mime_type) else {
                                return;
                            };
                            let bytes = bytes.clone();
                            // A slow reader must not hold up the next request.
                            std::thread::spawn(move || {
                                let mut file = std::fs::File::from(fd);
                                let _ = file.write_all(&bytes);
                            });
                        }
                        source_module::Event::Cancelled => {
                            source.destroy();
                            state.cancelled = true;
                        }
                        _ => {}
                    }
                }
            }

            impl Dispatch<device_module::$device, ()> for State {
                fn event(
                    state: &mut Self,
                    device: &device_module::$device,
                    event: device_module::Event,
                    _: &(),
                    _: &Connection,
                    _: &QueueHandle<Self>,
                ) {
                    match event {
                        // What others offer is of no interest here; dropped at once.
                        device_module::Event::Selection { id: Some(offer) }
                        | device_module::Event::PrimarySelection { id: Some(offer) } => {
                            offer.destroy();
                        }
                        device_module::Event::Finished => {
                            device.destroy();
                            state.cancelled = true;
                        }
                        _ => {}
                    }
                }

                event_created_child!(State, device_module::$device, [
                    device_module::EVT_DATA_OFFER_OPCODE => ($offer, ()),
                ]);
            }
        };
    };
}

data_control!(
    ext::ext_data_control_source_v1,
    ExtDataControlSourceV1,
    ext::ext_data_control_device_v1,
    ExtDataControlDeviceV1,
    ext::ext_data_control_offer_v1::ExtDataControlOfferV1
);
data_control!(
    wlr::zwlr_data_control_source_v1,
    ZwlrDataControlSourceV1,
    wlr::zwlr_data_control_device_v1,
    ZwlrDataControlDeviceV1,
    wlr::zwlr_data_control_offer_v1::ZwlrDataControlOfferV1
);

#[cfg(test)]
mod tests {
    use super::*;

    /// #11988: the standard edition first, then its predecessor, whatever the
    /// order the compositor names them in; X11 only for Mutter.
    #[test]
    fn way_follows_the_compositor() {
        let (ext, wlr) = (
            "ext_data_control_manager_v1",
            "zwlr_data_control_manager_v1",
        );
        assert_eq!(way(["wl_seat", wlr, ext]), Some(Way::ExtDataControl));
        assert_eq!(way([ext, wlr]), Some(Way::ExtDataControl));
        assert_eq!(way(["wl_seat", wlr]), Some(Way::WlrDataControl));
        assert_eq!(way(["gtk_shell1", wlr]), Some(Way::WlrDataControl));
        assert_eq!(way(["wl_seat", "gtk_shell1"]), Some(Way::X11));
        // Without data-control and without Mutter, an X11 copy would not
        // reach Wayland programs: GPUI's text is better than nothing.
        assert_eq!(way(["wl_seat", "wl_data_device_manager"]), None);
    }
}
