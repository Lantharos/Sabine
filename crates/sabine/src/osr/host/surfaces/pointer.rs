use sabine_platform::shell::{ButtonSource, DeviceEvent, MouseButton, MouseScrollDelta};

use crate::osr::host::native::OsrNativeHost;
use crate::surface::{ScrollDelta, SurfaceEvent};

const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;

/// A press over a surface that goes to the page first: the page hands it to
/// the surface when its own hit testing lands there rather than on something
/// it shows on top, so a press follows what the page shows under the
/// pointer even before the page told the window where the pointer is.
pub(in crate::osr::host) struct Claim {
    button: MouseButton,
    code: u32,
    at: (f64, f64),
    released: bool,
}

impl OsrNativeHost {
    /// Tells the surface under the pointer where it is. The page still
    /// hears of the move, for its cursor and hover styles.
    pub(in crate::osr::host) fn surface_pointer_moved(&mut self, x: f64, y: f64) {
        self.surface_input.pointer = Some((x, y));
        if self.surface_input.locked.is_some() {
            return;
        }
        let under = self
            .surface_input
            .grab
            .or_else(|| self.native_surfaces.input_at(x, y));
        self.point_surface(under, x, y);
    }

    /// The page's hit testing moved the pointer onto or off a surface, as
    /// when a dialog opens over it.
    pub(super) fn surface_hover_changed(&mut self) {
        if let Some((x, y)) = self.surface_input.pointer {
            self.surface_pointer_moved(x, y);
        }
    }

    pub(in crate::osr::host) fn surface_pointer_left(&mut self) {
        self.surface_input.pointer = None;
        self.surface_input.claims.clear();
        if let Some(id) = self.surface_input.grab.take() {
            for code in std::mem::take(&mut self.surface_input.buttons) {
                self.native_surfaces.tell(
                    id,
                    &SurfaceEvent::PointerButton {
                        code,
                        pressed: false,
                    },
                );
            }
        }
        self.leave_hovered();
    }

    pub(super) fn leave_hovered(&mut self) {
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
        let code = match button {
            ButtonSource::Mouse(button) => Some(BTN_LEFT + button_offset(*button)),
            ButtonSource::Unknown(code) => Some(u32::from(*code)),
            _ => None,
        };
        if pressed {
            self.surface_pressed(button, code, x, y)
        } else {
            code.is_some_and(|code| self.surface_released(code))
        }
    }

    /// The page's hit testing put the press of `button`, as the DOM numbers
    /// buttons, on surface `id`.
    pub(super) fn surface_claimed(&mut self, id: u64, button: u32) {
        let code = match button {
            0 => BTN_LEFT,
            1 => BTN_MIDDLE,
            2 => BTN_RIGHT,
            _ => return,
        };
        let claims = &mut self.surface_input.claims;
        let Some(index) = claims.iter().position(|claim| claim.code == code) else {
            return;
        };
        let claim = claims.remove(index);
        self.point_surface(Some(id), claim.at.0, claim.at.1);
        self.press_surface(id, code);
        if claim.released {
            self.surface_released(code);
        } else {
            self.set_mouse_button(Some(claim.button), false);
            self.forward_mouse_click(Some(claim.button), true, self.active_click_count);
        }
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

    fn surface_pressed(
        &mut self,
        button: &ButtonSource,
        code: Option<u32>,
        x: f64,
        y: f64,
    ) -> bool {
        self.surface_input.claims.retain(|claim| !claim.released);
        let held = self.surface_input.locked.or(self.surface_input.grab);
        if let (Some(id), Some(code)) = (held, code) {
            self.press_surface(id, code);
            return true;
        }
        if let (
            &ButtonSource::Mouse(
                button @ (MouseButton::Left | MouseButton::Right | MouseButton::Middle),
            ),
            Some(code),
        ) = (button, code)
            && self.native_surfaces.input_beneath(x, y)
        {
            self.surface_input.claims.push(Claim {
                button,
                code,
                at: (x, y),
                released: false,
            });
            return false;
        }
        if let (Some(id), Some(code)) = (self.native_surfaces.input_at(x, y), code) {
            self.press_surface(id, code);
            return true;
        }
        if self.surface_input.focused.is_some() {
            self.focus_surface(None);
        }
        false
    }

    fn surface_released(&mut self, code: u32) -> bool {
        if let Some(claim) = self
            .surface_input
            .claims
            .iter_mut()
            .find(|claim| claim.code == code && !claim.released)
        {
            claim.released = true;
            if self.surface_input.focused.is_some() {
                self.focus_surface(None);
            }
            return false;
        }
        let input = &mut self.surface_input;
        let target = if input.buttons.remove(&code) {
            input.locked.or(input.grab)
        } else {
            input.locked
        };
        let Some(id) = target else {
            return false;
        };
        self.native_surfaces.tell(
            id,
            &SurfaceEvent::PointerButton {
                code,
                pressed: false,
            },
        );
        if self.surface_input.buttons.is_empty() && self.surface_input.grab.take().is_some() {
            self.surface_hover_changed();
        }
        true
    }

    fn press_surface(&mut self, id: u64, code: u32) {
        self.surface_input.buttons.insert(code);
        self.surface_input.grab = Some(id);
        self.focus_surface(Some(id));
        self.native_surfaces.tell(
            id,
            &SurfaceEvent::PointerButton {
                code,
                pressed: true,
            },
        );
    }

    fn point_surface(&mut self, under: Option<u64>, x: f64, y: f64) {
        if self.surface_input.hovered != under {
            self.leave_hovered();
        }
        self.surface_input.hovered = under;
        if let Some(id) = under
            && let Some((x, y)) = self.native_surfaces.local_point(id, x, y)
        {
            self.native_surfaces
                .tell(id, &SurfaceEvent::PointerMotion { x, y });
        }
    }
}

/// How far after `BTN_LEFT` the kernel numbers a mouse button.
fn button_offset(button: MouseButton) -> u32 {
    match button {
        MouseButton::Left => 0,
        MouseButton::Right => 1,
        MouseButton::Middle => 2,
        MouseButton::Back => 3,
        MouseButton::Forward => 4,
        MouseButton::Other(index) => u32::from(index),
    }
}
