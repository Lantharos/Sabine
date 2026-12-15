use dpi::{PhysicalPosition, PhysicalSize, Position, Size};
use smithay_client_toolkit::activation::RequestData;
use smithay_client_toolkit::compositor::{Region, SurfaceData};
use smithay_client_toolkit::reexports::csd_frame::WindowState as ToplevelState;
use smithay_client_toolkit::seat::pointer::PointerData;
use wayland_client::Proxy;
use wayland_client::protocol::wl_pointer::WlPointer;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_protocols::wp::pointer_constraints::zv1::client::zwp_pointer_constraints_v1::Lifetime;
use wayland_protocols::xdg::shell::client::xdg_toplevel::ResizeEdge;

use crate::shell::{
    ActivationToken, CursorIcon, CustomCursor, Ime, ImeState, Monitor, ResizeDirection, Theme,
    UserAttention, WindowEvent, WindowLevel,
};

use super::super::cursor::{Cursor, PointerExtra};
use super::super::state::Context;
use super::super::{output, seat::text_input};
use super::{Window, WindowState};

impl Window {
    /// Asks for a new size, which the window takes at once unless the
    /// compositor holds it maximized, fullscreen or tiled.
    pub fn request_surface_size(&self, size: impl Into<Size>) -> Option<PhysicalSize<u32>> {
        let size = size.into();
        let resized = self.shared().send(|state, context| {
            if state.is_stateless() {
                let size = size.to_logical(state.scale);
                state.stateless_size = size;
                state.resize(size, &context.compositor);
            }
            state.surface_size()
        });
        self.request_redraw();
        Some(resized)
    }

    pub fn set_min_surface_size(&self, size: Option<Size>) {
        self.shared().send(|state, _| {
            state.min_size = size.map(|size| size.to_logical(state.scale));
            state.reload_size_limits();
        });
        self.request_redraw();
    }

    pub fn set_max_surface_size(&self, size: Option<Size>) {
        self.shared().send(|state, _| {
            state.max_size = size.map(|size| size.to_logical(state.scale));
            state.reload_size_limits();
        });
        self.request_redraw();
    }

    /// Where the window is on the desktop, which Wayland keeps to itself.
    pub fn outer_position(&self) -> Option<PhysicalPosition<i32>> {
        None
    }

    /// Wayland places windows itself.
    pub fn set_outer_position(&self, _position: impl Into<Position>) {}

    /// Wayland shows a window once it has content, and has no way to hide
    /// it again short of closing it.
    pub fn set_visible(&self, _visible: bool) {}

    /// Wayland leaves stacking to the compositor.
    pub fn set_window_level(&self, _level: WindowLevel) {}

    /// Wayland raises a window only with a token, through
    /// [`Window::activate`].
    pub fn focus_window(&self) {}

    pub fn set_title(&self, title: &str) {
        self.shared().send(|state, _| state.set_title(title));
        self.request_redraw();
    }

    pub fn set_resizable(&self, resizable: bool) {
        self.shared()
            .send(|state, _| state.set_resizable(resizable));
        self.request_redraw();
    }

    pub fn is_resizable(&self) -> bool {
        self.shared().lock().resizable
    }

    pub fn set_minimized(&self, minimized: bool) {
        if minimized {
            self.with_toplevel(|toplevel| toplevel.set_minimized());
        }
    }

    /// Wayland doesn't tell a window it was minimized.
    pub fn is_minimized(&self) -> Option<bool> {
        None
    }

    pub fn set_maximized(&self, maximized: bool) {
        self.with_toplevel(|toplevel| match maximized {
            true => toplevel.set_maximized(),
            false => toplevel.unset_maximized(),
        });
    }

    pub fn is_maximized(&self) -> bool {
        self.shared().lock().has_state(ToplevelState::MAXIMIZED)
    }

    /// Fills the monitor the window is on, without its frame.
    pub fn set_fullscreen(&self, fullscreen: bool) {
        self.with_toplevel(|toplevel| match fullscreen {
            true => toplevel.set_fullscreen(None),
            false => toplevel.unset_fullscreen(),
        });
    }

    pub fn is_fullscreen(&self) -> bool {
        self.shared().lock().has_state(ToplevelState::FULLSCREEN)
    }

    /// Whether the compositor tiled the window against other windows or
    /// the edges of the screen.
    pub fn is_tiled(&self) -> bool {
        self.shared().lock().has_state(ToplevelState::TILED)
    }

    /// The window's own theme, which Wayland leaves to the desktop's
    /// settings.
    pub fn theme(&self) -> Option<Theme> {
        None
    }

    fn with_toplevel(
        &self,
        request: impl FnOnce(&smithay_client_toolkit::shell::xdg::window::Window),
    ) {
        self.shared().send(|state, _| {
            if let Some(toplevel) = state.toplevel() {
                request(toplevel);
            }
        });
    }

    pub fn request_user_attention(&self, attention: Option<UserAttention>) {
        if attention.is_none() {
            return;
        }
        self.shared().send(|state, context| {
            let Some(activation) = &context.activation else {
                return;
            };
            if std::mem::replace(&mut state.attention_requested, true) {
                return;
            }
            activation.request_token(
                &context.queue,
                RequestData {
                    app_id: state.app_id.clone(),
                    seat_and_serial: None,
                    surface: Some(state.surface().clone()),
                    udata: state.id,
                },
            );
        });
    }

    /// Brings the window forward with a token from what the person just
    /// used.
    pub fn activate(&self, token: ActivationToken) -> Result<(), String> {
        self.shared().send(|state, context| {
            let activation = context
                .activation
                .as_ref()
                .ok_or("the compositor has no xdg-activation")?;
            activation.activate::<()>(state.surface(), token.0);
            Ok(())
        })
    }

    pub fn set_cursor(&self, icon: CursorIcon) {
        self.set_cursor_choice(Cursor::Named(icon));
    }

    pub fn set_custom_cursor(&self, cursor: &CustomCursor) {
        self.set_cursor_choice(Cursor::Custom(cursor.0.clone()));
    }

    fn set_cursor_choice(&self, cursor: Cursor) {
        self.shared().send(|state, context| {
            state.cursor = cursor;
            if state.cursor_visible {
                state.apply_cursor(&context.connection);
            }
        });
    }

    pub fn set_cursor_visible(&self, visible: bool) {
        self.shared().send(|state, context| {
            state.cursor_visible = visible;
            state.apply_cursor(&context.connection);
        });
    }

    /// Whether clicks land on the window or pass through to what is below.
    pub fn set_cursor_hittest(&self, hittest: bool) -> Result<(), String> {
        self.shared().send(|state, context| {
            if hittest {
                state.surface().set_input_region(None);
            } else {
                let region =
                    Region::new(&*context.compositor).map_err(|error| error.to_string())?;
                state.surface().set_input_region(Some(region.wl_region()));
            }
            Ok(())
        })
    }

    /// Holds the pointer in place, reporting only its movement.
    pub fn lock_cursor(&self, locked: bool) -> Result<(), String> {
        self.shared().send(|state, context| {
            if state.lock_cursor == locked {
                return Ok(());
            }
            state.lock_cursor = locked;
            for (_, pointer) in state.locked_pointers.drain(..) {
                pointer.destroy();
            }
            if locked {
                for pointer in state.live_pointers() {
                    state.lock_pointer(pointer.pointer(), context)?;
                }
            }
            Ok(())
        })
    }

    pub fn drag_window(&self) -> Result<(), String> {
        self.shared().send(|state, _| {
            let (seat, serial) = state.grab_serial().ok_or("no recent press to move with")?;
            let toplevel = state.toplevel().ok_or("an overlay can't move")?;
            toplevel.move_(&seat, serial);
            Ok(())
        })
    }

    pub fn drag_resize_window(&self, direction: ResizeDirection) -> Result<(), String> {
        self.shared().send(|state, _| {
            let (seat, serial) = state
                .grab_serial()
                .ok_or("no recent press to resize with")?;
            let toplevel = state.toplevel().ok_or("an overlay can't resize")?;
            toplevel.resize(&seat, serial, resize_edge(direction));
            Ok(())
        })
    }

    pub fn current_monitor(&self) -> Option<Monitor> {
        let state = self.shared().lock();
        let output = state
            .surface()
            .data::<SurfaceData<()>>()?
            .outputs()
            .next()?;
        output::monitor(&output)
    }

    /// Turns the input method on for a field, with what it may rely on
    /// from then on: the field's surrounding text only if `state` has it.
    pub fn enable_ime(&self, ime: &ImeState) -> Result<(), String> {
        self.shared().send(|state, _| {
            if state.ime.is_some() {
                return Err("the input method is already on".to_owned());
            }
            state.ime = Some(ime.clone());
            state.send_ime(true);
            Ok(())
        })?;
        self.shared()
            .context
            .push(self.id(), WindowEvent::Ime(Ime::Enabled));
        Ok(())
    }

    pub fn update_ime(&self, ime: &ImeState) -> Result<(), String> {
        self.shared().send(|state, _| {
            let current = state.ime.as_mut().ok_or("the input method is off")?;
            let surrounding = match (&current.surrounding, &ime.surrounding) {
                (None, _) => None,
                (Some(old), None) => Some(old.clone()),
                (Some(_), Some(new)) => Some(new.clone()),
            };
            *current = ImeState {
                surrounding,
                ..ime.clone()
            };
            state.send_ime(false);
            Ok::<_, String>(())
        })
    }

    pub fn disable_ime(&self) -> Result<(), String> {
        self.shared().send(|state, _| {
            state.ime = None;
            state.send_ime(true);
        });
        self.shared()
            .context
            .push(self.id(), WindowEvent::Ime(Ime::Disabled));
        Ok(())
    }
}

impl WindowState {
    pub fn is_stateless(&self) -> bool {
        !self.has_state(ToplevelState::MAXIMIZED)
            && !self.has_state(ToplevelState::FULLSCREEN)
            && !self.has_state(ToplevelState::TILED)
    }

    pub fn live_pointers(&mut self) -> Vec<std::sync::Arc<super::super::cursor::Pointer>> {
        self.pointers.retain(|pointer| pointer.strong_count() > 0);
        self.pointers
            .iter()
            .filter_map(std::sync::Weak::upgrade)
            .collect()
    }

    fn grab_serial(&mut self) -> Option<(WlSeat, u32)> {
        if let Some(touch) = &self.touch_down {
            return Some(touch.clone());
        }
        self.live_pointers().iter().find_map(|pointer| {
            let data = pointer.pointer().data::<PointerData<PointerExtra>>()?;
            Some((data.seat().clone(), data.latest_button_serial()?))
        })
    }

    /// Holds a pointer that is over the window in place, for as long as
    /// the window wants it locked.
    pub fn lock_pointer(&mut self, pointer: &WlPointer, context: &Context) -> Result<(), String> {
        if self
            .locked_pointers
            .iter()
            .any(|(locked, _)| locked == pointer)
        {
            return Ok(());
        }
        let locked = context
            .constraints
            .lock_pointer(
                self.surface(),
                pointer,
                None,
                Lifetime::Persistent,
                &context.queue,
            )
            .map_err(|error| error.to_string())?;
        self.locked_pointers.push((pointer.clone(), locked));
        Ok(())
    }

    pub fn send_ime(&self, toggled: bool) {
        for text_input in &self.text_inputs {
            text_input::send_state(text_input, self.ime.as_ref(), toggled);
        }
    }
}

fn resize_edge(direction: ResizeDirection) -> ResizeEdge {
    match direction {
        ResizeDirection::North => ResizeEdge::Top,
        ResizeDirection::NorthEast => ResizeEdge::TopRight,
        ResizeDirection::East => ResizeEdge::Right,
        ResizeDirection::SouthEast => ResizeEdge::BottomRight,
        ResizeDirection::South => ResizeEdge::Bottom,
        ResizeDirection::SouthWest => ResizeEdge::BottomLeft,
        ResizeDirection::West => ResizeEdge::Left,
        ResizeDirection::NorthWest => ResizeEdge::TopLeft,
    }
}
