use std::collections::BTreeSet;

use serde_json::json;
use winit::{event::KeyEvent, platform::scancode::PhysicalKeyExtScancode, window::CursorGrabMode};

use super::pointer::Claim;
use crate::osr::host::native::OsrNativeHost;
use crate::surface::SurfaceEvent;

/// Which native surface takes the keyboard and pointer instead of the page.
/// A button pressed on a surface keeps the pointer there until the last one
/// goes up, wherever it moves meanwhile.
#[derive(Default)]
pub(in crate::osr::host) struct SurfaceInput {
    pub(in crate::osr::host) focused: Option<u64>,
    pub(in crate::osr::host) locked: Option<u64>,
    pub(super) hovered: Option<u64>,
    pub(super) pointer: Option<(f64, f64)>,
    pub(super) grab: Option<u64>,
    pub(super) buttons: BTreeSet<u32>,
    pub(super) claims: Vec<Claim>,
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
        self.leave_hovered();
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
        if self.surface_input.grab == Some(id) {
            self.surface_input.grab = None;
            self.surface_input.buttons.clear();
        }
        self.surface_input.claims.clear();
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
