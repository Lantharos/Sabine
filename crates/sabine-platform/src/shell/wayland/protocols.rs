use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::globals::GlobalData;
use wayland_client::globals::GlobalList;
use wayland_client::{Connection, Proxy, QueueHandle};
use wayland_protocols::wp::fractional_scale::v1::client::wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1;
use wayland_protocols::wp::fractional_scale::v1::client::wp_fractional_scale_v1::{
    self, WpFractionalScaleV1,
};
use wayland_protocols::wp::pointer_gestures::zv1::client::zwp_pointer_gestures_v1::ZwpPointerGesturesV1;
use wayland_protocols::wp::tablet::zv2::client::zwp_tablet_manager_v2::ZwpTabletManagerV2;
use wayland_protocols::wp::text_input::zv3::client::zwp_text_input_manager_v3::ZwpTextInputManagerV3;
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;
use wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter;
use wayland_protocols::xdg::toplevel_icon::v1::client::xdg_toplevel_icon_manager_v1::XdgToplevelIconManagerV1;
use wayland_protocols::xdg::toplevel_icon::v1::client::xdg_toplevel_icon_v1::XdgToplevelIconV1;
use wayland_protocols::xdg::toplevel_tag::v1::client::xdg_toplevel_tag_manager_v1::XdgToplevelTagManagerV1;

use crate::shell::WindowId;

use super::state::State;

/// The optional globals Sabine binds beyond what the toolkit manages.
pub(super) struct Protocols {
    pub viewporter: Option<WpViewporter>,
    pub fractional_scale: Option<WpFractionalScaleManagerV1>,
    pub toplevel_tag: Option<XdgToplevelTagManagerV1>,
    pub toplevel_icon: Option<XdgToplevelIconManagerV1>,
    pub text_input: Option<ZwpTextInputManagerV3>,
    pub tablet: Option<ZwpTabletManagerV2>,
    pub gestures: Option<ZwpPointerGesturesV1>,
}

impl Protocols {
    pub fn bind(globals: &GlobalList, queue: &QueueHandle<State>) -> Self {
        Self {
            viewporter: globals.bind(queue, 1..=1, GlobalData).ok(),
            fractional_scale: globals.bind(queue, 1..=1, GlobalData).ok(),
            toplevel_tag: globals.bind(queue, 1..=1, GlobalData).ok(),
            toplevel_icon: globals.bind(queue, 1..=1, GlobalData).ok(),
            text_input: globals.bind(queue, 1..=1, GlobalData).ok(),
            tablet: globals.bind(queue, 1..=1, GlobalData).ok(),
            gestures: globals.bind(queue, 3..=3, GlobalData).ok(),
        }
    }
}

macro_rules! ignore_events {
    ($($interface:ty: $data:ty),* $(,)?) => {
        $(
            impl Dispatch2<$interface, State> for $data {
                fn event(
                    &self,
                    _: &mut State,
                    _: &$interface,
                    _: <$interface as Proxy>::Event,
                    _: &Connection,
                    _: &QueueHandle<State>,
                ) {
                }
            }
        )*
    };
}

ignore_events!(
    WpViewporter: GlobalData,
    WpViewport: GlobalData,
    WpFractionalScaleManagerV1: GlobalData,
    XdgToplevelTagManagerV1: GlobalData,
    XdgToplevelIconManagerV1: GlobalData,
    XdgToplevelIconV1: GlobalData,
    ZwpTextInputManagerV3: GlobalData,
    ZwpTabletManagerV2: GlobalData,
    ZwpPointerGesturesV1: GlobalData,
);

/// Ties a surface's preferred fractional scale back to its window.
pub(super) struct FractionalScaleData(pub WindowId);

impl Dispatch2<WpFractionalScaleV1, State> for FractionalScaleData {
    fn event(
        &self,
        state: &mut State,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            state.scale_changed(self.0, f64::from(scale) / 120.0, false);
        }
    }
}
