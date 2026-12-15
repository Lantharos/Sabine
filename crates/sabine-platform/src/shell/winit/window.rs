use std::sync::{Arc, Weak};

use ::winit::cursor::Cursor;
use ::winit::window::{
    CursorGrabMode, ImeCapabilities, ImeEnableRequest, ImeHint as WinitHint,
    ImePurpose as WinitPurpose, ImeRequest, ImeRequestData, ImeSurroundingText,
    ResizeDirection as WinitDirection, UserAttentionType, Window as WinitWindow,
    WindowLevel as WinitLevel,
};
use dpi::{PhysicalPosition, PhysicalSize, Position, Size};
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};

use crate::shell::{
    CursorIcon, CustomCursor, ImeHint, ImePurpose, ImeState, Monitor, ResizeDirection, Theme,
    UserAttention, WindowId, WindowLevel,
};

use super::{convert, monitor};

/// A window on the desktop. Clones refer to the same window, which closes
/// once the last of them is dropped.
#[derive(Clone, Debug)]
pub struct Window(pub(super) Arc<dyn WinitWindow>);

/// A window that may have closed already.
#[derive(Clone, Debug)]
pub struct WeakWindow(Weak<dyn WinitWindow>);

impl WeakWindow {
    pub fn upgrade(&self) -> Option<Window> {
        self.0.upgrade().map(Window)
    }
}

impl Window {
    /// Refers to the window without keeping it open.
    pub fn downgrade(&self) -> WeakWindow {
        WeakWindow(Arc::downgrade(&self.0))
    }

    pub fn id(&self) -> WindowId {
        convert::window_id(self.0.id())
    }

    pub fn request_redraw(&self) {
        self.0.request_redraw();
    }

    pub fn scale_factor(&self) -> f64 {
        self.0.scale_factor()
    }

    pub fn surface_size(&self) -> PhysicalSize<u32> {
        self.0.surface_size()
    }

    /// Asks for a new size, which the window takes at once where the
    /// desktop allows it.
    pub fn request_surface_size(&self, size: impl Into<Size>) -> Option<PhysicalSize<u32>> {
        self.0.request_surface_size(size.into())
    }

    pub fn set_min_surface_size(&self, size: Option<Size>) {
        self.0.set_min_surface_size(size);
    }

    pub fn set_max_surface_size(&self, size: Option<Size>) {
        self.0.set_max_surface_size(size);
    }

    /// Where the window is on the desktop, which Wayland keeps to itself.
    pub fn outer_position(&self) -> Option<PhysicalPosition<i32>> {
        self.0.outer_position().ok()
    }

    pub fn set_outer_position(&self, position: impl Into<Position>) {
        self.0.set_outer_position(position.into());
    }

    pub fn set_title(&self, title: &str) {
        self.0.set_title(title);
    }

    pub fn set_visible(&self, visible: bool) {
        self.0.set_visible(visible);
    }

    pub fn set_resizable(&self, resizable: bool) {
        self.0.set_resizable(resizable);
    }

    pub fn is_resizable(&self) -> bool {
        self.0.is_resizable()
    }

    pub fn set_minimized(&self, minimized: bool) {
        self.0.set_minimized(minimized);
    }

    pub fn is_minimized(&self) -> Option<bool> {
        self.0.is_minimized()
    }

    pub fn set_maximized(&self, maximized: bool) {
        self.0.set_maximized(maximized);
    }

    pub fn is_maximized(&self) -> bool {
        self.0.is_maximized()
    }

    /// Fills the monitor the window is on, without its frame.
    pub fn set_fullscreen(&self, fullscreen: bool) {
        self.0
            .set_fullscreen(fullscreen.then_some(::winit::monitor::Fullscreen::Borderless(None)));
    }

    pub fn is_fullscreen(&self) -> bool {
        self.0.fullscreen().is_some()
    }

    pub fn set_window_level(&self, level: WindowLevel) {
        self.0.set_window_level(match level {
            WindowLevel::Normal => WinitLevel::Normal,
            WindowLevel::AlwaysOnTop => WinitLevel::AlwaysOnTop,
        });
    }

    pub fn focus_window(&self) {
        self.0.focus_window();
    }

    pub fn request_user_attention(&self, attention: Option<UserAttention>) {
        self.0
            .request_user_attention(attention.map(|attention| match attention {
                UserAttention::Informational => UserAttentionType::Informational,
                UserAttention::Critical => UserAttentionType::Critical,
            }));
    }

    pub fn theme(&self) -> Option<Theme> {
        self.0.theme().map(convert::theme)
    }

    pub fn set_cursor(&self, icon: CursorIcon) {
        self.0.set_cursor(Cursor::Icon(icon));
    }

    pub fn set_custom_cursor(&self, cursor: &CustomCursor) {
        self.0.set_cursor(Cursor::Custom(cursor.0.clone()));
    }

    pub fn set_cursor_visible(&self, visible: bool) {
        self.0.set_cursor_visible(visible);
    }

    /// Whether clicks land on the window or pass through to what is below.
    pub fn set_cursor_hittest(&self, hittest: bool) -> Result<(), String> {
        self.0
            .set_cursor_hittest(hittest)
            .map_err(|error| error.to_string())
    }

    /// Holds the pointer in place, reporting only its movement.
    pub fn lock_cursor(&self, locked: bool) -> Result<(), String> {
        self.0
            .set_cursor_grab(if locked {
                CursorGrabMode::Locked
            } else {
                CursorGrabMode::None
            })
            .map_err(|error| error.to_string())
    }

    pub fn drag_window(&self) -> Result<(), String> {
        self.0.drag_window().map_err(|error| error.to_string())
    }

    pub fn drag_resize_window(&self, direction: ResizeDirection) -> Result<(), String> {
        self.0
            .drag_resize_window(match direction {
                ResizeDirection::North => WinitDirection::North,
                ResizeDirection::NorthEast => WinitDirection::NorthEast,
                ResizeDirection::East => WinitDirection::East,
                ResizeDirection::SouthEast => WinitDirection::SouthEast,
                ResizeDirection::South => WinitDirection::South,
                ResizeDirection::SouthWest => WinitDirection::SouthWest,
                ResizeDirection::West => WinitDirection::West,
                ResizeDirection::NorthWest => WinitDirection::NorthWest,
            })
            .map_err(|error| error.to_string())
    }

    pub fn current_monitor(&self) -> Option<Monitor> {
        self.0.current_monitor().as_ref().map(monitor::monitor)
    }

    /// Turns the input method on for a field, with what it may rely on
    /// from then on: the field's surrounding text only if `state` has it.
    pub fn enable_ime(&self, state: &ImeState) -> Result<(), String> {
        let mut capabilities = ImeCapabilities::new()
            .with_hint_and_purpose()
            .with_cursor_area();
        if state.surrounding.is_some() {
            capabilities = capabilities.with_surrounding_text();
        }
        let enable = ImeEnableRequest::new(capabilities, ime_data(state))
            .ok_or("the input method's state doesn't match what it was enabled with")?;
        self.ime_request(ImeRequest::Enable(enable))
    }

    pub fn update_ime(&self, state: &ImeState) -> Result<(), String> {
        self.ime_request(ImeRequest::Update(ime_data(state)))
    }

    pub fn disable_ime(&self) -> Result<(), String> {
        self.ime_request(ImeRequest::Disable)
    }

    fn ime_request(&self, request: ImeRequest) -> Result<(), String> {
        self.0
            .request_ime_update(request)
            .map_err(|error| error.to_string())
    }

    /// Brings the window forward with a token from what the person just
    /// used.
    #[cfg(target_os = "linux")]
    pub fn activate(&self, token: crate::shell::ActivationToken) -> Result<(), String> {
        use ::winit::platform::wayland::WindowExtWayland;
        self.0
            .activate(::winit::window::ActivationToken::from_raw(token.0))
            .map_err(|error| error.to_string())
    }

    /// Whether the compositor tiled the window against other windows or
    /// the edges of the screen.
    #[cfg(target_os = "linux")]
    pub fn is_tiled(&self) -> bool {
        use ::winit::platform::wayland::WindowExtWayland;
        self.0.is_tiled()
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn xdg_toplevel(&self) -> Option<std::ptr::NonNull<std::ffi::c_void>> {
        use ::winit::platform::wayland::WindowExtWayland;
        self.0.xdg_toplevel()
    }
}

impl HasWindowHandle for Window {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        self.0.window_handle()
    }
}

impl HasDisplayHandle for Window {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        self.0.display_handle()
    }
}

fn ime_data(state: &ImeState) -> ImeRequestData {
    let data = ImeRequestData::default()
        .with_hint_and_purpose(ime_hint(state.hint), ime_purpose(state.purpose))
        .with_cursor_area(state.cursor_position.into(), state.cursor_size.into());
    match state.surrounding.as_ref().and_then(|surrounding| {
        ImeSurroundingText::new(
            surrounding.text.clone(),
            surrounding.cursor,
            surrounding.anchor,
        )
        .ok()
    }) {
        Some(surrounding) => data.with_surrounding_text(surrounding),
        None => data,
    }
}

fn ime_purpose(purpose: ImePurpose) -> WinitPurpose {
    match purpose {
        ImePurpose::Normal => WinitPurpose::Normal,
        ImePurpose::Phone => WinitPurpose::Phone,
        ImePurpose::Url => WinitPurpose::Url,
        ImePurpose::Email => WinitPurpose::Email,
        ImePurpose::Number => WinitPurpose::Number,
    }
}

fn ime_hint(hint: ImeHint) -> WinitHint {
    [
        (hint.completion, WinitHint::COMPLETION),
        (hint.spellcheck, WinitHint::SPELLCHECK),
    ]
    .into_iter()
    .filter(|(wanted, _)| *wanted)
    .fold(WinitHint::NONE, |hint, (_, flag)| hint | flag)
}
