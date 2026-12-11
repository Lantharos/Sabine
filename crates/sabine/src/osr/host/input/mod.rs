#[cfg(windows)]
mod cloak;
mod drag;
mod keyboard;
mod latency;
mod pointer;
mod surface;

#[cfg(windows)]
pub(super) use cloak::Cloaking;
pub(super) use drag::DragState;
#[cfg(target_os = "linux")]
pub(super) use keyboard::InputPanelState;
pub(super) use keyboard::ShortcutInhibition;
#[cfg(windows)]
pub(super) use keyboard::TouchKeyboard;
#[cfg(target_os = "linux")]
pub(super) use latency::{FrameEnd, InputStamp};
pub(super) use latency::{InputKind, InputLatency};
#[cfg(target_os = "macos")]
pub(super) use pointer::Tablet;
pub(super) use pointer::{TouchState, WheelRemainder};

use std::time::Instant;

use winit::{
    event::{PointerKind, WindowEvent},
    event_loop::ActiveEventLoop,
    keyboard::{Key, NamedKey},
    window::WindowId,
};

use crate::osr::host::native::OsrNativeHost;

impl OsrNativeHost {
    pub(super) fn initialize(&mut self, event_loop: &dyn ActiveEventLoop) {
        #[cfg(target_os = "linux")]
        if self.display_lost {
            self.regain_display(event_loop);
            return;
        }
        if self.window.is_some() {
            return;
        }
        #[cfg(target_os = "linux")]
        self.connect_clipboard(event_loop);
        #[cfg(not(target_os = "linux"))]
        self.connect_clipboard();
        #[cfg(windows)]
        self.create_window(event_loop);
        #[cfg(not(windows))]
        if self.config.visible {
            self.launch_child_before_window(event_loop);
            self.create_window(event_loop);
        } else {
            self.launch_child();
        }
    }

    #[cfg(target_os = "linux")]
    pub(super) fn on_destroy_surfaces(&mut self) {
        self.lose_display();
    }

    pub(super) fn on_proxy_wake_up(&mut self, event_loop: &dyn ActiveEventLoop) {
        #[cfg(windows)]
        {
            self.forward_system_keys();
            self.sync_cloaking();
        }
        #[cfg(target_os = "linux")]
        {
            self.deliver_clipboard_drops();
            self.deliver_kestrel_answers();
            self.deliver_surface_notices();
        }
        #[cfg(target_os = "macos")]
        {
            self.deliver_pen_left();
            self.deliver_sheet_answer();
        }
        self.refresh_appearance();
        self.handle_accessibility_requests();
        self.run_menu_requests(event_loop);
        self.process_osr_events(event_loop);
    }

    pub(super) fn on_window_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        id: WindowId,
        event: WindowEvent,
    ) {
        #[cfg(target_os = "linux")]
        if matches!(event, WindowEvent::Destroyed) {
            self.closing_pages.retain(|(closed, _)| *closed != id);
        }
        let Some(window) = self.window.clone() else {
            return;
        };
        if id != window.id() {
            return;
        }
        #[cfg(target_os = "macos")]
        let event = self.tablet.retag(event);
        match event {
            WindowEvent::CloseRequested => self.close_requested(event_loop),
            WindowEvent::Destroyed if self.config.visible || self.closing_deadline.is_some() => {
                self.begin_close(event_loop)
            }
            WindowEvent::Destroyed => self.drop_hidden_window(),
            WindowEvent::SurfaceResized(size) => self.surface_resized(size),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale_factor_changed(scale_factor)
            }
            WindowEvent::Focused(focused) => self.focus_changed(focused),
            WindowEvent::Occluded(occluded) => self.set_occluded(occluded),
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => {
                #[cfg(target_os = "linux")]
                self.note_paste_key(&event);
                let pressed = event.state.is_pressed();
                let escape = event.logical_key == Key::Named(NamedKey::Escape);
                if self.sheets.is_open() {
                    #[cfg(not(target_os = "macos"))]
                    if pressed {
                        self.sheet_key_pressed(&event);
                    }
                } else if self.popup_menu.is_some() {
                    if pressed {
                        self.menu_key_pressed(&event.logical_key);
                    }
                } else if !(escape && pressed && self.cancel_page_drag()) {
                    #[cfg(target_os = "linux")]
                    if self.surface_key(&event) {
                        return;
                    }
                    self.send_key_event(&event);
                }
            }
            #[cfg(target_os = "linux")]
            WindowEvent::Ime(_) if self.surface_input.focused.is_some() => {}
            WindowEvent::Ime(ime) => self.forward_ime(ime),
            #[cfg(target_os = "windows")]
            WindowEvent::ThemeChanged(theme) => {
                self.retint_effect(theme);
                self.refresh_appearance();
            }
            #[cfg(not(target_os = "windows"))]
            WindowEvent::ThemeChanged(_) => self.refresh_appearance(),
            WindowEvent::Moved(_) => {
                #[cfg(target_os = "linux")]
                self.accessibility_window_moved();
                self.send_screen_origin();
                self.sync_active_frame_rate();
            }
            WindowEvent::RedrawRequested
                if self.config.visible && self.presented && !self.occluded =>
            {
                self.render();
            }
            WindowEvent::PointerMoved {
                position,
                source,
                primary,
                ..
            } => {
                self.set_occluded(false);
                #[cfg(target_os = "linux")]
                if primary {
                    let scale = self.scale();
                    self.surface_pointer_moved(position.x / scale, position.y / scale);
                }
                self.pointer_moved(event_loop, position, source, primary);
            }
            WindowEvent::PointerEntered {
                kind: PointerKind::TabletTool(kind),
                ..
            } => self.pen_entered(kind),
            WindowEvent::PointerLeft {
                position,
                kind,
                primary,
                ..
            } => {
                #[cfg(target_os = "linux")]
                if primary {
                    self.surface_pointer_left();
                }
                self.pointer_left(event_loop, position, kind, primary);
            }
            WindowEvent::PointerButton {
                state,
                position,
                button,
                primary,
                ..
            } => {
                self.set_occluded(false);
                #[cfg(target_os = "linux")]
                if primary && self.popup_menu.is_none() && !self.sheets.is_open() {
                    let scale = self.scale();
                    let (x, y) = (position.x / scale, position.y / scale);
                    if self.surface_pointer_button(&button, state.is_pressed(), x, y) {
                        return;
                    }
                }
                self.pointer_button(event_loop, state, position, button, primary);
            }
            WindowEvent::MouseWheel { .. }
                if self.popup_menu.is_some() || self.sheets.is_open() => {}
            #[cfg(target_os = "linux")]
            WindowEvent::MouseWheel { delta, .. } if self.surface_wheel(delta) => {}
            WindowEvent::MouseWheel { delta, .. } => self.forward_mouse_wheel(delta),
            WindowEvent::PinchGesture { delta, .. } => self.forward_pinch(delta),
            WindowEvent::RotationGesture { delta, .. } => self.forward_rotation(delta),
            WindowEvent::DragEntered { id, position } if !self.clipboard_owns_drops() => {
                self.drag_entered(event_loop, id, position);
            }
            WindowEvent::DragPosition { id, position, .. } => self.drag_moved(id, position),
            WindowEvent::DataTransferReceived { id, value, .. } => {
                self.drag_received(id, value.as_ref());
            }
            WindowEvent::DragDropped { id, .. } => self.drag_dropped(id),
            WindowEvent::DragLeft { id } => self.drag_left(id),
            WindowEvent::OutgoingDragDropped { id, action } if self.drag.outgoing() == Some(id) => {
                self.end_page_drag(action);
            }
            WindowEvent::OutgoingDragCanceled { id } if self.drag.outgoing() == Some(id) => {
                self.end_page_drag(None);
            }
            _ => {}
        }
    }

    pub(super) fn on_about_to_wait(&mut self, event_loop: &dyn ActiveEventLoop) -> Option<Instant> {
        let deadline = self.drive_deadlines(event_loop);
        self.sync_window_state();
        self.refresh_displays(event_loop);
        deadline
    }
}
