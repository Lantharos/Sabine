//! `kestrel_alert_v1`, through which the Kestrel compositor draws alerts for
//! apps, as sheets on their windows or on their own.

#![allow(
    non_upper_case_globals,
    non_camel_case_types,
    unused_imports,
    clippy::all
)]

use wayland_client;
use wayland_client::protocol::*;
use wayland_protocols::xdg::shell::client::*;

pub(crate) mod __interfaces {
    use wayland_client::protocol::__interfaces::*;
    use wayland_protocols::xdg::shell::client::__interfaces::*;
    wayland_scanner::generate_interfaces!("protocols/kestrel-alert-v1.xml");
}
use self::__interfaces::*;

wayland_scanner::generate_client_code!("protocols/kestrel-alert-v1.xml");
