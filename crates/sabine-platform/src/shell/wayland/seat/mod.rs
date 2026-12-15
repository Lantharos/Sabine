mod keyboard;
mod pointer;
mod tablet;
pub(super) mod text_input;
mod touch;

use std::collections::HashMap;
use std::sync::Arc;

use smithay_client_toolkit::data_device_manager::data_device::DataDevice;
use smithay_client_toolkit::globals::GlobalData;
use smithay_client_toolkit::seat::pointer::ThemeSpec;
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::protocol::wl_touch::WlTouch;
use wayland_client::{Connection, Proxy, QueueHandle};
use wayland_protocols::wp::pointer_gestures::zv1::client::zwp_pointer_gesture_pinch_v1::ZwpPointerGesturePinchV1;
use wayland_protocols::wp::relative_pointer::zv1::client::zwp_relative_pointer_v1::ZwpRelativePointerV1;
use wayland_protocols::wp::tablet::zv2::client::zwp_tablet_seat_v2::ZwpTabletSeatV2;
use wayland_protocols::wp::text_input::zv3::client::zwp_text_input_v3::ZwpTextInputV3;

use crate::shell::{ModifiersState, WindowId};

use super::cursor::{Pointer, PointerExtra};
use super::state::State;

pub(super) use keyboard::Keyboard;
pub(super) use pointer::PinchData;
pub(super) use tablet::TabletSeatData;
pub(super) use text_input::TextInputData;
pub(super) use touch::TouchPoint;

/// One seat's input devices and where their focus is.
pub(super) struct Seat {
    pub keyboard: Option<Keyboard>,
    pub pointer: Option<Arc<Pointer>>,
    pub relative_pointer: Option<ZwpRelativePointerV1>,
    pub pinch: Option<ZwpPointerGesturePinchV1>,
    pub touch: Option<WlTouch>,
    pub touches: HashMap<i32, TouchPoint>,
    pub text_input: Option<ZwpTextInputV3>,
    pub tablet: Option<ZwpTabletSeatV2>,
    pub data_device: Option<DataDevice>,
    pub modifiers: ModifiersState,
    pub keyboard_focus: Option<WindowId>,
    pub pointer_focus: Option<WindowId>,
}

impl Seat {
    pub fn forget_window(&mut self, id: WindowId) {
        if self.keyboard_focus == Some(id) {
            self.keyboard_focus = None;
        }
        if self.pointer_focus == Some(id) {
            self.pointer_focus = None;
        }
        self.touches.retain(|_, touch| touch.window != id);
    }
}

impl SeatHandler for State {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }

    fn new_seat(&mut self, _: &Connection, queue: &QueueHandle<Self>, seat: WlSeat) {
        let text_input = self
            .protocols
            .text_input
            .as_ref()
            .map(|manager| manager.get_text_input(&seat, queue, TextInputData::default()));
        let tablet = self
            .protocols
            .tablet
            .as_ref()
            .map(|manager| manager.get_tablet_seat(&seat, queue, TabletSeatData));
        let data_device = self
            .data_devices
            .as_ref()
            .map(|manager| manager.get_data_device(queue, &seat));
        self.seats.insert(
            seat.id(),
            Seat {
                keyboard: None,
                pointer: None,
                relative_pointer: None,
                pinch: None,
                touch: None,
                touches: HashMap::new(),
                text_input,
                tablet,
                data_device,
                modifiers: ModifiersState::default(),
                keyboard_focus: None,
                pointer_focus: None,
            },
        );
    }

    fn new_capability(
        &mut self,
        _: &Connection,
        queue: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        match capability {
            Capability::Keyboard => {
                let keyboard = Keyboard::new(&seat, queue);
                if let Some(entry) = self.seats.get_mut(&seat.id()) {
                    entry.keyboard = Some(keyboard);
                }
            }
            Capability::Pointer => self.add_pointer(&seat, queue),
            Capability::Touch => {
                let Ok(touch) = self.seat_state.get_touch(queue, &seat) else {
                    return;
                };
                if let Some(entry) = self.seats.get_mut(&seat.id()) {
                    entry.touch = Some(touch);
                }
            }
            _ => {}
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        let Some(entry) = self.seats.get_mut(&seat.id()) else {
            return;
        };
        match capability {
            Capability::Keyboard => entry.keyboard = None,
            Capability::Pointer => {
                if let Some(relative) = entry.relative_pointer.take() {
                    relative.destroy();
                }
                if let Some(pinch) = entry.pinch.take() {
                    pinch.destroy();
                }
                if let Some(pointer) = entry.pointer.take() {
                    pointer.pointer().release();
                }
            }
            Capability::Touch => {
                entry.touches.clear();
                if let Some(touch) = entry.touch.take() {
                    touch.release();
                }
            }
            _ => {}
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: WlSeat) {
        let Some(entry) = self.seats.remove(&seat.id()) else {
            return;
        };
        if let Some(text_input) = entry.text_input {
            text_input.destroy();
        }
        if let Some(tablet) = entry.tablet {
            tablet.destroy();
        }
    }
}

impl State {
    fn add_pointer(&mut self, seat: &WlSeat, queue: &QueueHandle<Self>) {
        let surface = self.context.compositor.create_surface(queue);
        let viewport = self
            .protocols
            .viewporter
            .as_ref()
            .map(|viewporter| viewporter.get_viewport(&surface, queue, GlobalData));
        let Ok(pointer) = self.seat_state.get_pointer_with_theme_and_data(
            queue,
            seat,
            self.shm.wl_shm(),
            surface,
            ThemeSpec::System,
            PointerExtra { viewport },
        ) else {
            return;
        };
        let relative_pointer = self
            .relative_pointers
            .get_relative_pointer(pointer.pointer(), queue)
            .ok();
        let pinch = self.protocols.gestures.as_ref().map(|gestures| {
            gestures.get_pinch_gesture(pointer.pointer(), queue, PinchData::default())
        });
        if let Some(entry) = self.seats.get_mut(&seat.id()) {
            entry.pointer = Some(Arc::new(pointer));
            entry.relative_pointer = relative_pointer;
            entry.pinch = pinch;
        }
    }

    pub fn seat(&self, seat: &WlSeat) -> Option<&Seat> {
        self.seats.get(&seat.id())
    }

    pub fn seat_mut(&mut self, seat: &WlSeat) -> Option<&mut Seat> {
        self.seats.get_mut(&seat.id())
    }
}
