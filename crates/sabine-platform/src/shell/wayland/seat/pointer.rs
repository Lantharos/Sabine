use std::sync::{Arc, Mutex};

use dpi::{LogicalPosition, PhysicalPosition};
use smithay_client_toolkit::compositor::SurfaceData;
use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::seat::pointer::{
    AxisScroll, PointerData, PointerEvent, PointerEventKind, PointerHandler,
};
use wayland_client::protocol::wl_pointer::WlPointer;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::{Connection, Proxy, QueueHandle};
use wayland_protocols::wp::pointer_gestures::zv1::client::zwp_pointer_gesture_pinch_v1::{
    self, ZwpPointerGesturePinchV1,
};

use crate::shell::{
    ButtonSource, ElementState, MouseButton, MouseScrollDelta, PointerKind, PointerSource,
    WindowEvent, WindowId,
};

use super::super::cursor::{Pointer, PointerExtra};
use super::super::state::State;

impl PointerHandler for State {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        pointer: &WlPointer,
        events: &[PointerEvent],
    ) {
        let Some(data) = pointer.data::<PointerData<PointerExtra>>() else {
            return;
        };
        let seat = data.seat().clone();
        let Some(themed) = self.seat(&seat).and_then(|seat| seat.pointer.clone()) else {
            return;
        };
        for event in events {
            let parent = event
                .surface
                .data::<SurfaceData<()>>()
                .and_then(SurfaceData::<()>::parent_surface);
            match parent {
                Some(parent) => {
                    if let Some(id) = self.window_id(parent) {
                        self.frame_pointer(id, &seat, &themed, event);
                    }
                }
                None => {
                    if let Some(id) = self.window_id(&event.surface) {
                        self.pointer_event(id, &seat, &themed, event);
                    }
                }
            }
        }
    }
}

impl State {
    pub fn physical_position(&self, id: WindowId, (x, y): (f64, f64)) -> PhysicalPosition<f64> {
        let scale = self.scale_factor(id).unwrap_or(1.0);
        LogicalPosition::new(x, y).to_physical(scale)
    }

    fn pointer_event(
        &mut self,
        id: WindowId,
        seat: &WlSeat,
        themed: &Arc<Pointer>,
        event: &PointerEvent,
    ) {
        let position = self.physical_position(id, event.position);
        let event = match event.kind {
            PointerEventKind::Enter { .. } => {
                self.pointer_entered(id, themed);
                if let Some(seat) = self.seat_mut(seat) {
                    seat.pointer_focus = Some(id);
                }
                WindowEvent::PointerEntered {
                    position,
                    primary: true,
                    kind: PointerKind::Mouse,
                }
            }
            PointerEventKind::Leave { .. } => {
                if let Some(window) = self.windows.get(&id) {
                    window.lock().pointers.retain(|pointer| {
                        pointer
                            .upgrade()
                            .is_some_and(|pointer| !Arc::ptr_eq(&pointer, themed))
                    });
                }
                if let Some(seat) = self.seat_mut(seat) {
                    seat.pointer_focus = None;
                }
                WindowEvent::PointerLeft {
                    position: Some(position),
                    primary: true,
                    kind: PointerKind::Mouse,
                }
            }
            PointerEventKind::Motion { .. } => WindowEvent::PointerMoved {
                position,
                primary: true,
                source: PointerSource::Mouse,
            },
            PointerEventKind::Press { button, .. } | PointerEventKind::Release { button, .. } => {
                let state = match event.kind {
                    PointerEventKind::Press { .. } => ElementState::Pressed,
                    _ => ElementState::Released,
                };
                WindowEvent::PointerButton {
                    state,
                    position,
                    primary: true,
                    button: ButtonSource::Mouse(mouse_button(button)),
                }
            }
            PointerEventKind::Axis {
                horizontal,
                vertical,
                ..
            } => {
                let scale = self.scale_factor(id).unwrap_or(1.0);
                let Some(delta) = scroll_delta(horizontal, vertical, scale) else {
                    return;
                };
                WindowEvent::MouseWheel { delta }
            }
        };
        self.push(id, event);
    }

    fn pointer_entered(&self, id: WindowId, themed: &Arc<Pointer>) {
        let Some(window) = self.windows.get(&id) else {
            return;
        };
        let mut state = window.lock();
        state.pointers.push(Arc::downgrade(themed));
        state.apply_cursor_to(themed, &self.context.connection);
        if state.lock_cursor
            && let Err(error) = state.lock_pointer(themed.pointer(), &self.context)
        {
            log::warn!("Can't lock the pointer: {error}");
        }
    }
}

fn mouse_button(button: u32) -> MouseButton {
    match button {
        0x110 => MouseButton::Left,
        0x111 => MouseButton::Right,
        0x112 => MouseButton::Middle,
        0x113 | 0x116 => MouseButton::Back,
        0x114 | 0x115 => MouseButton::Forward,
        button => MouseButton::Other(button as u16),
    }
}

fn scroll_delta(
    horizontal: AxisScroll,
    vertical: AxisScroll,
    scale: f64,
) -> Option<MouseScrollDelta> {
    if horizontal.value120 != 0 || vertical.value120 != 0 {
        return Some(MouseScrollDelta::LineDelta(
            -horizontal.value120 as f32 / 120.0,
            -vertical.value120 as f32 / 120.0,
        ));
    }
    if horizontal.discrete != 0 || vertical.discrete != 0 {
        return Some(MouseScrollDelta::LineDelta(
            -horizontal.discrete as f32,
            -vertical.discrete as f32,
        ));
    }
    if horizontal.absolute == 0.0 && vertical.absolute == 0.0 {
        return None;
    }
    let delta = LogicalPosition::new(-horizontal.absolute, -vertical.absolute).to_physical(scale);
    Some(MouseScrollDelta::PixelDelta(delta))
}

/// A two-finger pinch in progress over one of the windows.
#[derive(Default)]
pub(in super::super) struct PinchData {
    gesture: Mutex<Option<(WindowId, f64)>>,
}

impl Dispatch2<ZwpPointerGesturePinchV1, State> for PinchData {
    fn event(
        &self,
        state: &mut State,
        _: &ZwpPointerGesturePinchV1,
        event: zwp_pointer_gesture_pinch_v1::Event,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        let mut gesture = self.gesture.lock().unwrap();
        match event {
            zwp_pointer_gesture_pinch_v1::Event::Begin {
                surface, fingers, ..
            } => {
                *gesture = (fingers == 2)
                    .then(|| state.window_id(&surface))
                    .flatten()
                    .map(|id| (id, 1.0));
            }
            zwp_pointer_gesture_pinch_v1::Event::Update {
                scale, rotation, ..
            } => {
                let Some((id, previous)) = gesture.as_mut() else {
                    return;
                };
                let id = *id;
                let delta = scale - *previous;
                *previous = scale;
                if delta != 0.0 {
                    state.push(id, WindowEvent::PinchGesture { delta });
                }
                if rotation != 0.0 {
                    state.push(
                        id,
                        WindowEvent::RotationGesture {
                            delta: -rotation as f32,
                        },
                    );
                }
            }
            zwp_pointer_gesture_pinch_v1::Event::End { .. } => *gesture = None,
            _ => {}
        }
    }
}
