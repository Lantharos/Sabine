use std::ffi::{CStr, CString, c_char};
use std::fs::File;
use std::os::fd::OwnedFd;
use std::ptr::NonNull;

use memmap2::MmapOptions;
use smol_str::SmolStr;
use xkbcommon_dl::{
    XKB_MOD_NAME_ALT, XKB_MOD_NAME_CTRL, XKB_MOD_NAME_LOGO, XKB_MOD_NAME_SHIFT, XkbCommon,
    XkbCommonCompose, xkb_compose_compile_flags, xkb_compose_feed_result, xkb_compose_state,
    xkb_compose_state_flags, xkb_compose_status, xkb_compose_table, xkb_context, xkb_context_flags,
    xkb_keymap, xkb_keymap_compile_flags, xkb_keymap_format, xkb_state, xkb_state_component,
    xkbcommon_compose_option, xkbcommon_option,
};

use crate::shell::{Key, ModifiersState};

use super::keys;

/// The person's keyboard layout and what is held on it, through
/// libxkbcommon.
pub(super) struct Xkb {
    lib: &'static XkbCommon,
    context: NonNull<xkb_context>,
    layout: Option<Layout>,
    compose: Option<Compose>,
}

struct Layout {
    keymap: NonNull<xkb_keymap>,
    state: NonNull<xkb_state>,
}

struct Compose {
    lib: &'static XkbCommonCompose,
    table: NonNull<xkb_compose_table>,
    state: NonNull<xkb_compose_state>,
}

enum Composed {
    Ignored,
    Composing,
    Done(Option<SmolStr>),
    Cancelled,
}

impl Xkb {
    pub fn new() -> Option<Self> {
        let lib = xkbcommon_option()?;
        // SAFETY: the library is loaded, and a context needs nothing else.
        let context = NonNull::new(unsafe {
            (lib.xkb_context_new)(xkb_context_flags::XKB_CONTEXT_NO_FLAGS)
        })?;
        let compose = Compose::new(context);
        Some(Self {
            lib,
            context,
            layout: None,
            compose,
        })
    }

    pub fn set_keymap(&mut self, fd: OwnedFd, size: u32) {
        self.layout = None;
        let file = File::from(fd);
        // SAFETY: the compositor shares the keymap read-only and doesn't
        // change it while it is mapped.
        let Ok(map) = (unsafe {
            MmapOptions::new()
                .len(size as usize)
                .map_copy_read_only(&file)
        }) else {
            return;
        };
        // SAFETY: the buffer is the mapped keymap, alive for the call.
        let keymap = unsafe {
            (self.lib.xkb_keymap_new_from_buffer)(
                self.context.as_ptr(),
                map.as_ptr().cast(),
                map.len(),
                xkb_keymap_format::XKB_KEYMAP_FORMAT_TEXT_V1,
                xkb_keymap_compile_flags::XKB_KEYMAP_COMPILE_NO_FLAGS,
            )
        };
        let Some(keymap) = NonNull::new(keymap) else {
            log::warn!("The compositor sent a keymap xkbcommon can't read");
            return;
        };
        // SAFETY: the keymap was just created.
        let Some(state) = NonNull::new(unsafe { (self.lib.xkb_state_new)(keymap.as_ptr()) }) else {
            // SAFETY: nothing else holds the keymap.
            unsafe { (self.lib.xkb_keymap_unref)(keymap.as_ptr()) };
            return;
        };
        self.layout = Some(Layout { keymap, state });
        self.reset_compose();
    }

    pub fn update_modifiers(&mut self, depressed: u32, latched: u32, locked: u32, group: u32) {
        if let Some(layout) = &self.layout {
            // SAFETY: the state belongs to the live layout.
            unsafe {
                (self.lib.xkb_state_update_mask)(
                    layout.state.as_ptr(),
                    depressed,
                    latched,
                    locked,
                    0,
                    0,
                    group,
                );
            }
        }
    }

    pub fn modifiers(&self) -> ModifiersState {
        let Some(layout) = &self.layout else {
            return ModifiersState::default();
        };
        let active = |name: &[u8]| {
            // SAFETY: the name is a NUL-terminated modifier name and the
            // state belongs to the live layout.
            unsafe {
                (self.lib.xkb_state_mod_name_is_active)(
                    layout.state.as_ptr(),
                    name.as_ptr().cast(),
                    xkb_state_component::XKB_STATE_MODS_EFFECTIVE,
                ) > 0
            }
        };
        ModifiersState {
            shift: active(XKB_MOD_NAME_SHIFT),
            control: active(XKB_MOD_NAME_CTRL),
            alt: active(XKB_MOD_NAME_ALT),
            meta: active(XKB_MOD_NAME_LOGO),
        }
    }

    pub fn repeats(&self, keycode: u32) -> bool {
        self.layout.as_ref().is_some_and(|layout| {
            // SAFETY: the keymap belongs to the live layout.
            unsafe { (self.lib.xkb_keymap_key_repeats)(layout.keymap.as_ptr(), keycode) == 1 }
        })
    }

    /// What a key means now, and the text it types when pressed.
    pub fn key(&mut self, keycode: u32, pressed: bool) -> (Key, Option<SmolStr>) {
        let Some(layout) = &self.layout else {
            return (Key::Unidentified, None);
        };
        // SAFETY: the state belongs to the live layout.
        let keysym =
            unsafe { (self.lib.xkb_state_key_get_one_sym)(layout.state.as_ptr(), keycode) };
        let mut text = pressed.then(|| self.state_text(layout, keycode)).flatten();
        let mut composed = None;
        if pressed && let Some(compose) = &self.compose {
            match compose.feed(keysym) {
                Composed::Ignored => {}
                Composed::Composing | Composed::Cancelled => text = None,
                Composed::Done(result) => {
                    text.clone_from(&result);
                    composed = result;
                }
            }
        }
        let key = if let Some(named) = keys::named(keysym) {
            Key::Named(named)
        } else if let Some(accent) = keys::dead(keysym) {
            Key::Dead(accent)
        } else if let Some(composed) = composed {
            Key::Character(composed)
        } else {
            self.keysym_text(keysym)
                .map_or(Key::Unidentified, Key::Character)
        };
        (key, text)
    }

    pub fn reset_compose(&self) {
        if let Some(compose) = &self.compose {
            // SAFETY: the compose state is alive.
            unsafe { (compose.lib.xkb_compose_state_reset)(compose.state.as_ptr()) };
        }
    }

    fn state_text(&self, layout: &Layout, keycode: u32) -> Option<SmolStr> {
        read_utf8(|buffer, size| {
            // SAFETY: the buffer holds `size` bytes and the state belongs to
            // the live layout.
            unsafe {
                (self.lib.xkb_state_key_get_utf8)(layout.state.as_ptr(), keycode, buffer, size)
            }
        })
    }

    fn keysym_text(&self, keysym: u32) -> Option<SmolStr> {
        read_utf8(|buffer, size| {
            // SAFETY: the buffer holds `size` bytes.
            unsafe { (self.lib.xkb_keysym_to_utf8)(keysym, buffer, size) - 1 }
        })
        .filter(|text| !text.chars().any(char::is_control))
    }
}

impl Drop for Xkb {
    fn drop(&mut self) {
        self.layout = None;
        self.compose = None;
        // SAFETY: nothing uses the context once the layout and compose
        // tables that refer to it are gone.
        unsafe { (self.lib.xkb_context_unref)(self.context.as_ptr()) };
    }
}

impl Drop for Layout {
    fn drop(&mut self) {
        let lib = xkbcommon_option().expect("loaded before a layout existed");
        // SAFETY: the layout owns both references.
        unsafe {
            (lib.xkb_state_unref)(self.state.as_ptr());
            (lib.xkb_keymap_unref)(self.keymap.as_ptr());
        }
    }
}

impl Compose {
    fn new(context: NonNull<xkb_context>) -> Option<Self> {
        let lib = xkbcommon_compose_option()?;
        let locale = ["LC_ALL", "LC_CTYPE", "LANG"]
            .into_iter()
            .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
            .unwrap_or_else(|| "C".to_owned());
        let locale = CString::new(locale).ok()?;
        // SAFETY: the context is alive and the locale is NUL-terminated.
        let table = NonNull::new(unsafe {
            (lib.xkb_compose_table_new_from_locale)(
                context.as_ptr(),
                locale.as_ptr(),
                xkb_compose_compile_flags::XKB_COMPOSE_COMPILE_NO_FLAGS,
            )
        })?;
        // SAFETY: the table was just created.
        let Some(state) = NonNull::new(unsafe {
            (lib.xkb_compose_state_new)(
                table.as_ptr(),
                xkb_compose_state_flags::XKB_COMPOSE_STATE_NO_FLAGS,
            )
        }) else {
            // SAFETY: nothing else holds the table.
            unsafe { (lib.xkb_compose_table_unref)(table.as_ptr()) };
            return None;
        };
        Some(Self { lib, table, state })
    }

    fn feed(&self, keysym: u32) -> Composed {
        // SAFETY: the compose state is alive.
        let fed = unsafe { (self.lib.xkb_compose_state_feed)(self.state.as_ptr(), keysym) };
        if fed == xkb_compose_feed_result::XKB_COMPOSE_FEED_IGNORED {
            return Composed::Ignored;
        }
        // SAFETY: the compose state is alive.
        match unsafe { (self.lib.xkb_compose_state_get_status)(self.state.as_ptr()) } {
            xkb_compose_status::XKB_COMPOSE_NOTHING => Composed::Ignored,
            xkb_compose_status::XKB_COMPOSE_COMPOSING => Composed::Composing,
            xkb_compose_status::XKB_COMPOSE_CANCELLED => {
                // SAFETY: the compose state is alive.
                unsafe { (self.lib.xkb_compose_state_reset)(self.state.as_ptr()) };
                Composed::Cancelled
            }
            xkb_compose_status::XKB_COMPOSE_COMPOSED => {
                let text = read_utf8(|buffer, size| {
                    // SAFETY: the buffer holds `size` bytes.
                    unsafe {
                        (self.lib.xkb_compose_state_get_utf8)(self.state.as_ptr(), buffer, size)
                    }
                });
                // SAFETY: the compose state is alive.
                unsafe { (self.lib.xkb_compose_state_reset)(self.state.as_ptr()) };
                Composed::Done(text)
            }
        }
    }
}

impl Drop for Compose {
    fn drop(&mut self) {
        // SAFETY: the compose state and its table are owned here.
        unsafe {
            (self.lib.xkb_compose_state_unref)(self.state.as_ptr());
            (self.lib.xkb_compose_table_unref)(self.table.as_ptr());
        }
    }
}

/// Reads text from a libxkbcommon call that writes UTF-8 into a buffer and
/// returns its length without the terminating NUL.
fn read_utf8(write: impl Fn(*mut c_char, usize) -> i32) -> Option<SmolStr> {
    let mut buffer = [0u8; 64];
    let length = usize::try_from(write(buffer.as_mut_ptr().cast(), buffer.len())).ok()?;
    if length == 0 {
        return None;
    }
    if length < buffer.len() {
        return CStr::from_bytes_until_nul(&buffer)
            .ok()?
            .to_str()
            .ok()
            .map(SmolStr::new);
    }
    let mut heap = vec![0u8; length + 1];
    write(heap.as_mut_ptr().cast(), heap.len());
    heap.pop();
    String::from_utf8(heap).ok().map(SmolStr::from)
}
