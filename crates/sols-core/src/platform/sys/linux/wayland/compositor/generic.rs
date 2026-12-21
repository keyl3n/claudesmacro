//! Compositors with the "foreign toplevel" protocol (labwc, Wayfire, river, niri and others). It
//! lists the windows and focuses them, but doesn't say where they are: Sober has to be in
//! fullscreen, where that is known.

use wayland_protocols_wlr::foreign_toplevel::v1::client::zwlr_foreign_toplevel_handle_v1::ZwlrForeignToplevelHandleV1;

use super::{Compositor, Win};
use crate::platform::sys::wayland::display::display;

pub struct Generic;

fn ask(
    id: u128,
    f: impl FnOnce(&ZwlrForeignToplevelHandleV1, &wayland_client::protocol::wl_seat::WlSeat),
) -> Result<(), String> {
    display().ok_or("no Wayland display")?.on_toplevel(id, f);
    Ok(())
}

impl Compositor for Generic {
    fn name(&self) -> &'static str {
        "one with the foreign toplevel protocol"
    }

    fn windows(&self) -> Result<Vec<Win>, String> {
        Ok(display().ok_or("no Wayland display")?.toplevels())
    }

    fn activate(&self, id: u128) -> Result<(), String> {
        ask(id, |t, seat| {
            t.unset_minimized();
            t.activate(seat);
        })
    }

    fn maximize(&self, id: u128) -> Result<(), String> {
        ask(id, |t, _| t.set_maximized())
    }
}
