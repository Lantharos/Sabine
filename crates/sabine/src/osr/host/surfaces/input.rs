use std::collections::BTreeSet;

use serde_json::json;
use winit::{
    event::{ButtonSource, DeviceEvent, KeyEvent, MouseScrollDelta},
    platform::scancode::PhysicalKeyExtScancode,
    window::CursorGrabMode,
};

use crate::osr::host::native::OsrNativeHost;
use crate::surface::{ScrollDelta, SurfaceEvent};

const BTN_LEFT: u32 = 0x110;

/// Which native surface takes the keyboard and pointer instead of the page.
#[derive(Default)]
pub(in crate::osr::host) struct SurfaceInput {
    pub(in crate::osr::host) focused: Option<u64>,
    pub(in crate::osr::host) locked: Option<u64>,
    hovered: Option<u64>,
    pressed: BTreeSet<u32>,
}

impl OsrNativeHost {
    /// Sends a key to the focused surface. Returns whether it took the key.
    pub(in crate::osr::host) fn surface_key(&mut self, event: &KeyEvent) -> bool {
        let Some(id) = self.surface_input.focused else {
            return false;
        };
        let Some(code) = event.physical_key.to_scancode() else {
            return true;
        };
        let pressed = event.state.is_pressed();
        if event.repeat {
            return true;
        }
        if pressed {
            self.surface_input.pressed.insert(code);
        } else {
            self.surface_input.pressed.remove(&code);
        }
        self.native_surfaces
            .tell(id, &SurfaceEvent::Key { code, pressed });
        true
    }

    /// Tells the surface under the pointer where it is. The page still
    /// hears of the move, for its cursor and hover styles.
    pub(in crate::osr::host) fn surface_pointer_moved(&mut self, x: f64, y: f64) {
        if self.surface_input.locked.is_some() {
            return;
        }
        let under = self.native_surfaces.input_at(x, y);
        if let Some(left) = self
            .surface_input
            .hovered
            .filter(|&hovered| Some(hovered) != under)
        {
            self.native_surfaces.tell(left, &SurfaceEvent::PointerLeft);
        }
        self.surface_input.hovered = under;
        if let Some(id) = under
            && let Some((x, y)) = self.native_surfaces.local_point(id, x, y)
        {
            self.native_surfaces
                .tell(id, &SurfaceEvent::PointerMotion { x, y });
        }
    }

    pub(in crate::osr::host) fn surface_pointer_left(&mut self) {
        if let Some(id) = self.surface_input.hovered.take() {
            self.native_surfaces.tell(id, &SurfaceEvent::PointerLeft);
        }
    }

    /// Sends a button to the surface under the pointer, which takes the keys
    /// on a press; a press elsewhere gives them back to the page. Returns
    /// whether a surface took the button.
    pub(in crate::osr::host) fn surface_pointer_button(
        &mut self,
        button: &ButtonSource,
        pressed: bool,
        x: f64,
        y: f64,
    ) -> bool {
        let target = self
            .surface_input
            .locked
            .or_else(|| self.native_surfaces.input_at(x, y));
        let Some(id) = target else {
            if pressed && self.surface_input.focused.is_some() {
                self.focus_surface(None);
            }
            return false;
        };
        let code = match button {
            ButtonSource::Mouse(button) => BTN_LEFT + *button as u32,
            ButtonSource::Unknown(code) => u32::from(*code),
            _ => return false,
        };
        if pressed {
            self.focus_surface(Some(id));
        }
        self.native_surfaces
            .tell(id, &SurfaceEvent::PointerButton { code, pressed });
        true
    }

    pub(in crate::osr::host) fn surface_wheel(&mut self, delta: MouseScrollDelta) -> bool {
        let Some(id) = self.surface_input.locked.or(self.surface_input.hovered) else {
            return false;
        };
        let delta = match delta {
            MouseScrollDelta::LineDelta(x, y) => ScrollDelta::Lines {
                x: f64::from(x),
                y: f64::from(y),
            },
            MouseScrollDelta::PixelDelta(position) => ScrollDelta::Pixels {
                x: position.x,
                y: position.y,
            },
            _ => return false,
        };
        self.native_surfaces.tell(id, &SurfaceEvent::Scroll(delta));
        true
    }

    pub(in crate::osr::host) fn surface_device_event(&mut self, event: &DeviceEvent) {
        if let (Some(id), DeviceEvent::PointerMotion { delta: (dx, dy) }) =
            (self.surface_input.locked, event)
        {
            self.native_surfaces
                .tell(id, &SurfaceEvent::PointerRelative { dx: *dx, dy: *dy });
        }
    }

    /// The window lost the keyboard: keys held go up in the surface, and the
    /// pointer comes free.
    pub(in crate::osr::host) fn surfaces_lost_keyboard(&mut self) {
        if let Some(id) = self.surface_input.focused {
            self.release_keys(id);
        }
        if self.surface_input.locked.is_some() {
            self.unlock_surface_pointer();
        }
    }

    pub(in crate::osr::host) fn focus_surface(&mut self, id: Option<u64>) {
        let previous = self.surface_input.focused;
        if previous == id {
            return;
        }
        self.surface_input.focused = id;
        if let Some(previous) = previous {
            self.release_keys(previous);
            self.native_surfaces
                .tell(previous, &SurfaceEvent::Focus(false));
            self.native_surfaces
                .emit(previous, json!({ "type": "focus", "focused": false }));
        }
        if let Some(id) = id {
            self.native_surfaces.tell(id, &SurfaceEvent::Focus(true));
            self.native_surfaces
                .emit(id, json!({ "type": "focus", "focused": true }));
        }
        let inhibit = id
            .and_then(|id| self.native_surfaces.options(id))
            .is_some_and(|options| options.inhibit_shortcuts);
        if let Err(error) = self.inhibit_surface_shortcuts(inhibit) {
            sabine_runtime::report_error("surface", error);
        }
    }

    pub(in crate::osr::host) fn lock_surface_pointer(&mut self, id: u64) -> Result<(), String> {
        if self.surface_input.locked == Some(id) {
            return Ok(());
        }
        if self.surface_input.locked.is_some() {
            self.unlock_surface_pointer();
        }
        let window = self.window.clone().ok_or("the window is not open")?;
        window
            .set_cursor_grab(CursorGrabMode::Locked)
            .map_err(|error| format!("the desktop does not lock the pointer: {error}"))?;
        window.set_cursor_visible(false);
        self.surface_input.locked = Some(id);
        self.surface_pointer_left();
        self.native_surfaces
            .tell(id, &SurfaceEvent::PointerLock(true));
        self.native_surfaces
            .emit(id, json!({ "type": "pointerlock", "locked": true }));
        Ok(())
    }

    pub(in crate::osr::host) fn unlock_surface_pointer(&mut self) {
        let Some(id) = self.surface_input.locked.take() else {
            return;
        };
        if let Some(window) = &self.window {
            let _ = window.set_cursor_grab(CursorGrabMode::None);
            window.set_cursor_visible(true);
        }
        self.native_surfaces
            .tell(id, &SurfaceEvent::PointerLock(false));
        self.native_surfaces
            .emit(id, json!({ "type": "pointerlock", "locked": false }));
    }

    /// Takes the keyboard and pointer from surface `id` as it goes away.
    pub(in crate::osr::host) fn release_surface_input(&mut self, id: u64) {
        if self.surface_input.locked == Some(id) {
            self.unlock_surface_pointer();
        }
        if self.surface_input.focused == Some(id) {
            self.focus_surface(None);
        }
        if self.surface_input.hovered == Some(id) {
            self.surface_input.hovered = None;
        }
    }

    fn release_keys(&mut self, id: u64) {
        for code in std::mem::take(&mut self.surface_input.pressed) {
            self.native_surfaces.tell(
                id,
                &SurfaceEvent::Key {
                    code,
                    pressed: false,
                },
            );
        }
    }
}
