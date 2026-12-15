use std::ptr::NonNull;

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, RawDisplayHandle, WaylandDisplayHandle,
};
use wayland_client::Connection;

pub(super) fn handle(connection: &Connection) -> Result<DisplayHandle<'_>, HandleError> {
    let display =
        NonNull::new(connection.backend().display_ptr().cast()).ok_or(HandleError::Unavailable)?;
    let raw = RawDisplayHandle::Wayland(WaylandDisplayHandle::new(display));
    // SAFETY: the display stays connected for as long as the connection
    // it was borrowed from.
    Ok(unsafe { DisplayHandle::borrow_raw(raw) })
}

/// A connection to the compositor that keeps its display open.
pub(super) struct OwnedDisplay(pub Connection);

impl HasDisplayHandle for OwnedDisplay {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        handle(&self.0)
    }
}
