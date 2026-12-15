use std::sync::Mutex;

use smithay_client_toolkit::compositor::SurfaceData;
use smithay_client_toolkit::dispatch2::Dispatch2;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Proxy, QueueHandle, WEnum, event_created_child};
use wayland_protocols::wp::tablet::zv2::client::zwp_tablet_pad_dial_v2::ZwpTabletPadDialV2;
use wayland_protocols::wp::tablet::zv2::client::zwp_tablet_pad_group_v2::{
    self, ZwpTabletPadGroupV2,
};
use wayland_protocols::wp::tablet::zv2::client::zwp_tablet_pad_ring_v2::ZwpTabletPadRingV2;
use wayland_protocols::wp::tablet::zv2::client::zwp_tablet_pad_strip_v2::ZwpTabletPadStripV2;
use wayland_protocols::wp::tablet::zv2::client::zwp_tablet_pad_v2::{self, ZwpTabletPadV2};
use wayland_protocols::wp::tablet::zv2::client::zwp_tablet_seat_v2::{self, ZwpTabletSeatV2};
use wayland_protocols::wp::tablet::zv2::client::zwp_tablet_tool_v2::{
    self, ButtonState, Type, ZwpTabletToolV2,
};
use wayland_protocols::wp::tablet::zv2::client::zwp_tablet_v2::ZwpTabletV2;

use crate::shell::{
    ButtonSource, ElementState, Force, PointerKind, PointerSource, TabletToolButton,
    TabletToolData, TabletToolKind, TabletToolTilt, WindowEvent,
};

use super::super::state::State;

const BTN_STYLUS: u32 = 0x14b;
const BTN_STYLUS2: u32 = 0x14c;

/// A seat's tablets, which announce each tool as it first comes near.
pub(in super::super) struct TabletSeatData;

impl Dispatch2<ZwpTabletSeatV2, State> for TabletSeatData {
    event_created_child!(State, ZwpTabletSeatV2, [
        zwp_tablet_seat_v2::EVT_TABLET_ADDED_OPCODE => (ZwpTabletV2, Ignored),
        zwp_tablet_seat_v2::EVT_TOOL_ADDED_OPCODE => (ZwpTabletToolV2, ToolData::default()),
        zwp_tablet_seat_v2::EVT_PAD_ADDED_OPCODE => (ZwpTabletPadV2, Ignored),
    ]);

    fn event(
        &self,
        _: &mut State,
        _: &ZwpTabletSeatV2,
        _: zwp_tablet_seat_v2::Event,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
    }
}

#[derive(Default)]
struct ToolData(Mutex<Tool>);

struct Tool {
    kind: TabletToolKind,
    data: TabletToolData,
    surface: Option<WlSurface>,
    position: (f64, f64),
    pending: Vec<Change>,
}

impl Default for Tool {
    fn default() -> Self {
        Self {
            kind: TabletToolKind::Pen,
            data: TabletToolData::default(),
            surface: None,
            position: (0.0, 0.0),
            pending: Vec::new(),
        }
    }
}

enum Change {
    Entered(WlSurface),
    Left,
    Moved,
    Button(TabletToolButton, ElementState),
}

impl Dispatch2<ZwpTabletToolV2, State> for ToolData {
    fn event(
        &self,
        state: &mut State,
        _: &ZwpTabletToolV2,
        event: zwp_tablet_tool_v2::Event,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        let mut tool = self.0.lock().unwrap();
        match event {
            zwp_tablet_tool_v2::Event::Type {
                tool_type: WEnum::Value(kind),
            } => {
                tool.kind = match kind {
                    Type::Pen => TabletToolKind::Pen,
                    Type::Eraser => TabletToolKind::Eraser,
                    Type::Brush => TabletToolKind::Brush,
                    Type::Pencil => TabletToolKind::Pencil,
                    Type::Airbrush => TabletToolKind::Airbrush,
                    Type::Finger => TabletToolKind::Finger,
                    Type::Mouse => TabletToolKind::Mouse,
                    Type::Lens => TabletToolKind::Lens,
                    _ => return,
                };
            }
            zwp_tablet_tool_v2::Event::ProximityIn { surface, .. } => {
                tool.pending.push(Change::Entered(surface));
            }
            zwp_tablet_tool_v2::Event::ProximityOut => tool.pending.push(Change::Left),
            zwp_tablet_tool_v2::Event::Down { .. } => tool.pending.push(Change::Button(
                TabletToolButton::Contact,
                ElementState::Pressed,
            )),
            zwp_tablet_tool_v2::Event::Up => tool.pending.push(Change::Button(
                TabletToolButton::Contact,
                ElementState::Released,
            )),
            zwp_tablet_tool_v2::Event::Motion { x, y } => {
                tool.position = (x, y);
                tool.pending.push(Change::Moved);
            }
            zwp_tablet_tool_v2::Event::Pressure { pressure } => {
                tool.data.force =
                    Some(Force::Normalized(f64::from(pressure) / f64::from(u16::MAX)));
            }
            zwp_tablet_tool_v2::Event::Tilt { tilt_x, tilt_y } => {
                tool.data.tilt = Some(TabletToolTilt {
                    x: tilt_x as i8,
                    y: tilt_y as i8,
                });
            }
            zwp_tablet_tool_v2::Event::Button {
                button,
                state: WEnum::Value(button_state),
                ..
            } => {
                let button = match button {
                    BTN_STYLUS => TabletToolButton::Barrel,
                    BTN_STYLUS2 => TabletToolButton::Other(1),
                    button => TabletToolButton::Other(button as u16),
                };
                let button_state = match button_state {
                    ButtonState::Pressed => ElementState::Pressed,
                    _ => ElementState::Released,
                };
                tool.pending.push(Change::Button(button, button_state));
            }
            zwp_tablet_tool_v2::Event::Frame { .. } => state.apply_tool_frame(&mut tool),
            _ => {}
        }
    }
}

impl State {
    fn apply_tool_frame(&mut self, tool: &mut Tool) {
        let kind = tool.kind;
        for change in std::mem::take(&mut tool.pending) {
            if let Change::Entered(surface) = &change {
                tool.surface = Some(surface.clone());
            }
            let Some(id) = tool
                .surface
                .as_ref()
                .filter(|surface| {
                    surface
                        .data::<SurfaceData<()>>()
                        .is_some_and(|data| data.parent_surface().is_none())
                })
                .and_then(|surface| self.window_id(surface))
            else {
                continue;
            };
            let position = self.physical_position(id, tool.position);
            let event = match change {
                Change::Entered(_) => WindowEvent::PointerEntered {
                    position,
                    primary: true,
                    kind: PointerKind::TabletTool(kind),
                },
                Change::Moved => WindowEvent::PointerMoved {
                    position,
                    primary: true,
                    source: PointerSource::TabletTool {
                        kind,
                        data: tool.data,
                    },
                },
                Change::Button(button, state) => WindowEvent::PointerButton {
                    state,
                    position,
                    primary: true,
                    button: ButtonSource::TabletTool {
                        kind,
                        button,
                        data: tool.data,
                    },
                },
                Change::Left => {
                    tool.surface = None;
                    tool.data = TabletToolData::default();
                    WindowEvent::PointerLeft {
                        position: Some(position),
                        primary: true,
                        kind: PointerKind::TabletTool(kind),
                    }
                }
            };
            self.push(id, event);
        }
    }
}

/// A tablet, pad or pad control, whose events Sabine leaves to the
/// compositor.
struct Ignored;

macro_rules! ignore_tablet_parts {
    ($($interface:ty $([$($child:tt)*])?),* $(,)?) => {
        $(
            impl Dispatch2<$interface, State> for Ignored {
                $(event_created_child!(State, $interface, [$($child)*]);)?

                fn event(&self, _: &mut State, _: &$interface, _: <$interface as Proxy>::Event, _: &Connection, _: &QueueHandle<State>) {}
            }
        )*
    };
}

ignore_tablet_parts!(
    ZwpTabletV2,
    ZwpTabletPadV2 [zwp_tablet_pad_v2::EVT_GROUP_OPCODE => (ZwpTabletPadGroupV2, Ignored)],
    ZwpTabletPadGroupV2 [
        zwp_tablet_pad_group_v2::EVT_RING_OPCODE => (ZwpTabletPadRingV2, Ignored),
        zwp_tablet_pad_group_v2::EVT_STRIP_OPCODE => (ZwpTabletPadStripV2, Ignored),
        zwp_tablet_pad_group_v2::EVT_DIAL_OPCODE => (ZwpTabletPadDialV2, Ignored),
    ],
    ZwpTabletPadRingV2,
    ZwpTabletPadStripV2,
    ZwpTabletPadDialV2,
);
