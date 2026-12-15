use dpi::PhysicalPosition;
use smithay_client_toolkit::compositor::SurfaceData;
use smithay_client_toolkit::reexports::csd_frame::FrameClick;
use smithay_client_toolkit::seat::touch::{TouchData, TouchHandler};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::protocol::wl_touch::WlTouch;
use wayland_client::{Connection, Proxy, QueueHandle};

use crate::shell::{
    ButtonSource, ElementState, FingerId, PointerKind, PointerSource, WindowEvent, WindowId,
};

use super::super::state::State;

/// A finger on one of the windows.
pub(in super::super) struct TouchPoint {
    pub window: WindowId,
    pub position: PhysicalPosition<f64>,
    pub primary: bool,
    pub frame: bool,
}

impl TouchHandler for State {
    fn down(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        touch: &WlTouch,
        serial: u32,
        time: u32,
        surface: WlSurface,
        id: i32,
        position: (f64, f64),
    ) {
        let Some(seat) = touch
            .data::<TouchData<()>>()
            .map(|data| data.seat().clone())
        else {
            return;
        };
        let parent = surface
            .data::<SurfaceData<()>>()
            .and_then(SurfaceData::<()>::parent_surface)
            .cloned();
        let frame = parent.is_some();
        let Some(window) = self.window_id(parent.as_ref().unwrap_or(&surface)) else {
            return;
        };
        if frame {
            self.frame_hover(window, &surface, position);
            self.frame_click(window, &seat, serial, time, FrameClick::Normal, true);
        }
        let position = self.physical_position(window, position);
        let Some(entry) = self.seat_mut(&seat) else {
            return;
        };
        let primary = entry.touches.is_empty();
        entry.touches.insert(
            id,
            TouchPoint {
                window,
                position,
                primary,
                frame,
            },
        );
        if frame {
            return;
        }
        if let Some(shared) = self.windows.get(&window) {
            shared.lock().touch_down = Some((seat, serial));
        }
        let finger_id = finger(id);
        self.push(
            window,
            WindowEvent::PointerEntered {
                position,
                primary,
                kind: PointerKind::Touch(finger_id),
            },
        );
        self.push(
            window,
            WindowEvent::PointerButton {
                state: ElementState::Pressed,
                position,
                primary,
                button: ButtonSource::Touch {
                    finger_id,
                    force: None,
                },
            },
        );
    }

    fn up(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        touch: &WlTouch,
        serial: u32,
        time: u32,
        id: i32,
    ) {
        let Some(seat) = touch
            .data::<TouchData<()>>()
            .map(|data| data.seat().clone())
        else {
            return;
        };
        let Some(point) = self
            .seat_mut(&seat)
            .and_then(|entry| entry.touches.remove(&id))
        else {
            return;
        };
        if point.frame {
            self.frame_click(point.window, &seat, serial, time, FrameClick::Normal, false);
            return;
        }
        if let Some(shared) = self.windows.get(&point.window) {
            shared.lock().touch_down = None;
        }
        let finger_id = finger(id);
        self.push(
            point.window,
            WindowEvent::PointerButton {
                state: ElementState::Released,
                position: point.position,
                primary: point.primary,
                button: ButtonSource::Touch {
                    finger_id,
                    force: None,
                },
            },
        );
        self.push(
            point.window,
            WindowEvent::PointerLeft {
                position: Some(point.position),
                primary: point.primary,
                kind: PointerKind::Touch(finger_id),
            },
        );
    }

    fn motion(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        touch: &WlTouch,
        _: u32,
        id: i32,
        position: (f64, f64),
    ) {
        let Some(seat) = touch
            .data::<TouchData<()>>()
            .map(|data| data.seat().clone())
        else {
            return;
        };
        let Some(window) = self
            .seat(&seat)
            .and_then(|entry| entry.touches.get(&id))
            .filter(|point| !point.frame)
            .map(|point| point.window)
        else {
            return;
        };
        let position = self.physical_position(window, position);
        let Some(point) = self
            .seat_mut(&seat)
            .and_then(|entry| entry.touches.get_mut(&id))
        else {
            return;
        };
        point.position = position;
        let primary = point.primary;
        self.push(
            window,
            WindowEvent::PointerMoved {
                position,
                primary,
                source: PointerSource::Touch {
                    finger_id: finger(id),
                    force: None,
                },
            },
        );
    }

    fn shape(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlTouch,
        _: i32,
        _: f64,
        _: f64,
    ) {
    }

    fn orientation(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlTouch, _: i32, _: f64) {}

    fn cancel(&mut self, _: &Connection, _: &QueueHandle<Self>, touch: &WlTouch) {
        let Some(seat) = touch
            .data::<TouchData<()>>()
            .map(|data| data.seat().clone())
        else {
            return;
        };
        let Some(entry) = self.seat_mut(&seat) else {
            return;
        };
        let points = entry.touches.drain().collect::<Vec<_>>();
        for (id, point) in points.into_iter().filter(|(_, point)| !point.frame) {
            self.push(
                point.window,
                WindowEvent::PointerLeft {
                    position: Some(point.position),
                    primary: point.primary,
                    kind: PointerKind::Touch(finger(id)),
                },
            );
        }
    }
}

fn finger(id: i32) -> FingerId {
    FingerId(id as u64)
}
