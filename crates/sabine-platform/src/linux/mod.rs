use std::sync::OnceLock;

mod foreign_parent;
pub(crate) mod kestrel;
pub(crate) mod kestrel_alert;
pub(crate) mod kestrel_glass;
mod parent_window;
pub mod portal;
pub(crate) mod wayland;

pub use foreign_parent::ForeignParent;
pub use parent_window::ParentWindow;

static SESSION_BUS_ADDRESS: OnceLock<String> = OnceLock::new();

/// Points session-bus connections opened in this process at `address`, so
/// confined apps do not have to mutate `DBUS_SESSION_BUS_ADDRESS` while other
/// threads are running.
pub fn set_session_bus_address(address: String) {
    let _ = SESSION_BUS_ADDRESS.set(address);
}

pub fn session_bus_builder() -> zbus::connection::Builder<'static> {
    match SESSION_BUS_ADDRESS.get() {
        Some(address) => zbus::connection::Builder::address(address.as_str()),
        None => zbus::connection::Builder::session(),
    }
}

pub async fn session_bus() -> zbus::Result<zbus::Connection> {
    session_bus_builder().build().await
}
