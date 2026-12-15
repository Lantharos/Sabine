mod keys;
mod xkb;

use std::time::Duration;

use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::reexports::calloop::RegistrationToken;
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};
use wayland_client::backend::ObjectId;
use wayland_client::protocol::wl_keyboard::{self, KeyState, KeymapFormat, WlKeyboard};
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::{Connection, Proxy, QueueHandle, WEnum};

use crate::shell::{ElementState, KeyEvent, ModifiersState, WindowEvent, WindowId};

use super::super::state::State;
use xkb::Xkb;

/// A seat's keyboard, its layout, and the key it is repeating.
pub(in super::super) struct Keyboard {
    keyboard: WlKeyboard,
    xkb: Option<Xkb>,
    delay: Duration,
    gap: Option<Duration>,
    repeat: Option<(u32, RegistrationToken)>,
}

impl Keyboard {
    pub fn new(seat: &WlSeat, queue: &QueueHandle<State>) -> Self {
        Self {
            keyboard: seat.get_keyboard(queue, KeyboardData(seat.id())),
            xkb: Xkb::new(),
            delay: Duration::from_millis(200),
            gap: Some(Duration::from_millis(40)),
            repeat: None,
        }
    }

    fn event(&mut self, key: u32, state: ElementState, repeat: bool) -> KeyEvent {
        let (logical_key, text) = match &mut self.xkb {
            Some(xkb) => xkb.key(key + 8, state.is_pressed()),
            None => (crate::shell::Key::Unidentified, None),
        };
        KeyEvent {
            logical_key,
            code: keys::code(key),
            scancode: Some(key),
            text,
            state,
            repeat,
        }
    }

    fn modifiers(&self) -> ModifiersState {
        self.xkb.as_ref().map(Xkb::modifiers).unwrap_or_default()
    }

    fn stop_repeat(&mut self, state: &State) {
        if let Some((_, token)) = self.repeat.take() {
            state.loop_handle.remove(token);
        }
    }
}

impl Drop for Keyboard {
    fn drop(&mut self) {
        self.keyboard.release();
    }
}

pub(in super::super) struct KeyboardData(ObjectId);

impl Dispatch2<WlKeyboard, State> for KeyboardData {
    fn event(
        &self,
        state: &mut State,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        let Some(mut keyboard) = state
            .seats
            .get_mut(&self.0)
            .and_then(|seat| seat.keyboard.take())
        else {
            return;
        };
        state.keyboard_event(&self.0, &mut keyboard, event);
        if let Some(seat) = state.seats.get_mut(&self.0) {
            seat.keyboard = Some(keyboard);
        }
    }
}

impl State {
    fn keyboard_event(
        &mut self,
        seat: &ObjectId,
        keyboard: &mut Keyboard,
        event: wl_keyboard::Event,
    ) {
        match event {
            wl_keyboard::Event::Keymap { format, fd, size } => {
                if let (WEnum::Value(KeymapFormat::XkbV1), Some(xkb)) = (format, &mut keyboard.xkb)
                {
                    xkb.set_keymap(fd, size);
                }
            }
            wl_keyboard::Event::Enter { surface, .. } => {
                let Some(id) = self.window_id(&surface) else {
                    return;
                };
                let focused_before = self.keyboard_focused(id);
                if let Some(entry) = self.seats.get_mut(seat) {
                    entry.keyboard_focus = Some(id);
                }
                if !focused_before {
                    self.push(id, WindowEvent::Focused(true));
                }
                let modifiers = keyboard.modifiers();
                if modifiers != ModifiersState::default() {
                    self.push(id, WindowEvent::ModifiersChanged(modifiers));
                }
            }
            wl_keyboard::Event::Leave { .. } => {
                keyboard.stop_repeat(self);
                if let Some(xkb) = &keyboard.xkb {
                    xkb.reset_compose();
                }
                let Some(id) = self
                    .seats
                    .get_mut(seat)
                    .and_then(|entry| entry.keyboard_focus.take())
                else {
                    return;
                };
                self.push(id, WindowEvent::ModifiersChanged(ModifiersState::default()));
                if !self.keyboard_focused(id) {
                    self.push(id, WindowEvent::Focused(false));
                }
            }
            wl_keyboard::Event::Key {
                key,
                state: key_state,
                ..
            } => {
                let Some(id) = self.seats.get(seat).and_then(|entry| entry.keyboard_focus) else {
                    return;
                };
                let (state, repeat) = match key_state {
                    WEnum::Value(KeyState::Pressed) => (ElementState::Pressed, false),
                    WEnum::Value(KeyState::Repeated) => (ElementState::Pressed, true),
                    _ => (ElementState::Released, false),
                };
                match state {
                    ElementState::Pressed if !repeat => self.start_repeat(seat, keyboard, key),
                    ElementState::Released
                        if keyboard
                            .repeat
                            .as_ref()
                            .is_some_and(|(held, _)| *held == key) =>
                    {
                        keyboard.stop_repeat(self);
                    }
                    _ => {}
                }
                let event = keyboard.event(key, state, repeat);
                self.push(id, WindowEvent::KeyboardInput(event));
            }
            wl_keyboard::Event::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => {
                if let Some(xkb) = &mut keyboard.xkb {
                    xkb.update_modifiers(mods_depressed, mods_latched, mods_locked, group);
                }
                let modifiers = keyboard.modifiers();
                let Some(entry) = self.seats.get_mut(seat) else {
                    return;
                };
                entry.modifiers = modifiers;
                if let Some(id) = entry.keyboard_focus {
                    self.push(id, WindowEvent::ModifiersChanged(modifiers));
                }
            }
            wl_keyboard::Event::RepeatInfo { rate, delay } => {
                keyboard.delay = Duration::from_millis(delay.max(0) as u64);
                keyboard.gap = (rate > 0).then(|| Duration::from_micros(1_000_000 / rate as u64));
            }
            _ => {}
        }
    }

    fn keyboard_focused(&self, id: WindowId) -> bool {
        self.seats
            .values()
            .any(|seat| seat.keyboard_focus == Some(id))
    }

    fn start_repeat(&mut self, seat: &ObjectId, keyboard: &mut Keyboard, key: u32) {
        keyboard.stop_repeat(self);
        let Some(gap) = keyboard.gap else {
            return;
        };
        if !keyboard
            .xkb
            .as_ref()
            .is_some_and(|xkb| xkb.repeats(key + 8))
        {
            return;
        }
        let seat = seat.clone();
        let timer = Timer::from_duration(keyboard.delay);
        let Ok(token) = self.loop_handle.insert_source(timer, move |_, _, state| {
            match state.repeat_key(&seat, key) {
                true => TimeoutAction::ToDuration(gap),
                false => TimeoutAction::Drop,
            }
        }) else {
            return;
        };
        keyboard.repeat = Some((key, token));
    }

    fn repeat_key(&mut self, seat: &ObjectId, key: u32) -> bool {
        let Some(entry) = self.seats.get_mut(seat) else {
            return false;
        };
        let (Some(id), Some(keyboard)) = (entry.keyboard_focus, entry.keyboard.as_mut()) else {
            return false;
        };
        if keyboard
            .repeat
            .as_ref()
            .is_none_or(|(held, _)| *held != key)
        {
            return false;
        }
        let event = keyboard.event(key, ElementState::Pressed, true);
        self.push(id, WindowEvent::KeyboardInput(event));
        true
    }
}
