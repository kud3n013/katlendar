//! Brings an open window to the front on Wayland with the leave another
//! program was given for it (an `xdg-activation` token): a launcher, a bar,
//! a second copy of Katlendar. winit takes such a token only for a window
//! that opens, so this one is handed to the compositor here.

use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use wayland_client::backend::{Backend, ObjectId};
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{wl_registry::WlRegistry, wl_surface::WlSurface};
use wayland_client::{delegate_noop, Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::XdgActivationV1;

struct Quiet;

impl Dispatch<WlRegistry, GlobalListContents> for Quiet {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(Quiet: XdgActivationV1);

/// Has the compositor bring `window` forward with `token`. The compositor
/// decides whether it does. Nothing happens on X11, where a window may take
/// the front by itself, and without the protocol.
pub fn activate(window: &(impl HasWindowHandle + HasDisplayHandle), token: &str) {
    let (Ok(surface), Ok(display)) = (window.window_handle(), window.display_handle()) else {
        return;
    };
    let (RawWindowHandle::Wayland(surface), RawDisplayHandle::Wayland(display)) =
        (surface.as_raw(), display.as_raw())
    else {
        return;
    };
    // SAFETY: both pointers are of the open window, which `window` is
    // borrowed from, and nothing made of them is kept past this call
    let (connection, surface) = unsafe {
        let connection = Connection::from_backend(Backend::from_foreign_display(
            display.display.as_ptr().cast(),
        ));
        let id = ObjectId::from_ptr(WlSurface::interface(), surface.surface.as_ptr().cast());
        (connection, id)
    };
    let Some(surface) = surface
        .ok()
        .and_then(|id| WlSurface::from_id(&connection, id).ok())
    else {
        return;
    };
    let Ok((globals, queue)) = registry_queue_init::<Quiet>(&connection) else {
        return;
    };
    if let Ok(activation) = globals.bind::<XdgActivationV1, _, _>(&queue.handle(), 1..=1, ()) {
        activation.activate(token.to_string(), &surface);
        activation.destroy();
        let _ = connection.flush();
    }
}
