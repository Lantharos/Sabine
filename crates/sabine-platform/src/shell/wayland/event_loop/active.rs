use std::cell::{Cell, RefCell};

use raw_window_handle::HasDisplayHandle;
use smithay_client_toolkit::reexports::calloop::LoopHandle;
use smithay_client_toolkit::reexports::calloop::ping::Ping;
use wayland_client::Connection;

use crate::shell::{
    CustomCursor, DndAction, DragIcon, DragId, DragKind, Monitor, OutgoingDrag, WindowAttributes,
    WindowEvent, WindowId,
};

use super::super::cursor::{self, Image};
use super::super::display::OwnedDisplay;
use super::super::output;
use super::super::state::{Event, State};
use super::super::window::Window;
use super::EventLoopProxy;
use super::connection::Wayland;

/// The running event loop, handed to an [`App`](crate::shell::App) with
/// every event.
pub struct ActiveEventLoop {
    pub(super) state: RefCell<State>,
    wayland: RefCell<Option<Wayland>>,
    exit: Cell<bool>,
    proxy: Ping,
    waker: Ping,
}

impl ActiveEventLoop {
    pub(super) fn new(state: State, wayland: Wayland, proxy: Ping, waker: Ping) -> Self {
        Self {
            state: RefCell::new(state),
            wayland: RefCell::new(Some(wayland)),
            exit: Cell::new(false),
            proxy,
            waker,
        }
    }

    pub fn create_window(&self, attributes: WindowAttributes) -> Result<Window, String> {
        let window = self.state.borrow_mut().create_window(attributes)?;
        let wayland = self.wayland.borrow();
        let wayland = wayland.as_ref().expect("connected while running");
        let mut state = self.state.borrow_mut();
        wayland.with_queue(|queue| {
            queue
                .roundtrip(&mut *state)
                .map_err(|error| error.to_string())?;
            while !window.is_configured() {
                queue
                    .blocking_dispatch(&mut *state)
                    .map_err(|error| error.to_string())?;
            }
            Ok(window)
        })
    }

    pub fn create_proxy(&self) -> EventLoopProxy {
        EventLoopProxy(self.proxy.clone())
    }

    /// The connection to the display the loop runs on.
    pub fn display(&self) -> impl HasDisplayHandle + use<> {
        OwnedDisplay(self.connection())
    }

    pub fn exit(&self) {
        self.exit.set(true);
    }

    pub fn monitors(&self) -> Vec<Monitor> {
        let state = self.state.borrow();
        state
            .outputs
            .outputs()
            .filter_map(|output| output::monitor(&output))
            .collect()
    }

    /// Wayland has no primary monitor.
    pub fn primary_monitor(&self) -> Option<Monitor> {
        None
    }

    /// A pointer picture from straight RGBA pixels, with the pointer's tip
    /// at the hotspot.
    pub fn create_custom_cursor(
        &self,
        rgba: Vec<u8>,
        width: u16,
        height: u16,
        hotspot: (u16, u16),
    ) -> Result<CustomCursor, String> {
        if rgba.len() != usize::from(width) * usize::from(height) * 4 {
            return Err("the cursor's pixels don't match its size".to_owned());
        }
        let state = self.state.borrow();
        let image = Image::new(
            &state.shm,
            &state.context.queue,
            &rgba,
            width.into(),
            height.into(),
        )?;
        Ok(CustomCursor(cursor::CustomCursor::new(image, hotspot)))
    }

    /// Asks for the content of a drag over a window, which arrives as a
    /// [`WindowEvent::DragData`]. Returns false when the drag doesn't carry
    /// that kind.
    pub fn fetch_drag(&self, id: DragId, kind: DragKind) -> bool {
        self.state.borrow_mut().fetch_drag(id, kind)
    }

    /// Tells the desktop which drops the window would accept now.
    pub fn set_drag_actions(&self, id: DragId, actions: &[DndAction]) {
        self.state.borrow_mut().set_drag_actions(id, actions);
    }

    pub fn start_drag(
        &self,
        window: &Window,
        drag: OutgoingDrag,
        actions: &[DndAction],
        icon: Option<DragIcon>,
    ) -> Result<DragId, String> {
        self.state
            .borrow_mut()
            .start_drag(window.id(), drag, actions, icon)
    }

    pub(super) fn connection(&self) -> Connection {
        self.state.borrow().context.connection.clone()
    }

    pub(super) fn reset_exit(&self) {
        self.exit.set(false);
    }

    pub(super) fn exiting(&self) -> bool {
        self.exit.get()
    }

    pub(super) fn replace(
        &self,
        connection: Connection,
        handle: &LoopHandle<'static, State>,
    ) -> Result<(), String> {
        if let Some(old) = self.wayland.borrow_mut().take() {
            old.remove(handle);
        }
        let (wayland, mut state) = Wayland::connect(connection, handle, self.waker.clone())?;
        state.woken = self.state.borrow().woken;
        *self.state.borrow_mut() = state;
        *self.wayland.borrow_mut() = Some(wayland);
        Ok(())
    }

    pub(super) fn has_pending(&self) -> bool {
        let state = self.state.borrow();
        state.woken
            || !state.events.is_empty()
            || !state.updates.is_empty()
            || !state.context.events.lock().unwrap().is_empty()
            || state.windows.values().any(|window| {
                window.is_closed() || window.wants_redraw() || window.lock().frame_is_dirty()
            })
    }

    pub(super) fn close_dropped_windows(&self) -> Vec<WindowId> {
        let mut state = self.state.borrow_mut();
        let closed = state
            .windows
            .iter()
            .filter(|(_, window)| window.is_closed())
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();
        for id in &closed {
            state.forget_window(*id);
        }
        closed
    }

    pub(super) fn take_updates(&self) -> Vec<(WindowId, WindowEvent)> {
        let mut state = self.state.borrow_mut();
        let updates = std::mem::take(&mut state.updates);
        let mut events = Vec::new();
        for (id, update) in updates {
            let Some(window) = state.windows.get(&id) else {
                continue;
            };
            let (scale, size) = {
                let window = window.lock();
                (window.scale, window.surface_size())
            };
            if update.scale_changed {
                events.push((
                    id,
                    WindowEvent::ScaleFactorChanged {
                        scale_factor: scale,
                    },
                ));
            }
            if update.resized {
                events.push((id, WindowEvent::SurfaceResized(size)));
            }
            if let Some(occluded) = update.occluded {
                events.push((id, WindowEvent::Occluded(occluded)));
            }
            if update.close {
                events.push((id, WindowEvent::CloseRequested));
            }
        }
        events
    }

    pub(super) fn take_events(&self) -> Vec<Event> {
        let mut state = self.state.borrow_mut();
        let mut events = std::mem::take(&mut state.events);
        events.append(&mut state.context.events.lock().unwrap());
        events
    }

    pub(super) fn take_redraws(&self) -> Vec<WindowId> {
        let state = self.state.borrow();
        state
            .windows
            .values()
            .filter(|window| {
                let frame_drawn = window.lock().refresh_frame();
                window.take_redraw() || frame_drawn
            })
            .map(|window| window.id)
            .collect()
    }
}
