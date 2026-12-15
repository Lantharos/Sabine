use cursor_icon::CursorIcon;
use dpi::{LogicalSize, Position};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(pub(super) u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Theme {
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WindowLevel {
    #[default]
    Normal,
    AlwaysOnTop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResizeDirection {
    North,
    NorthEast,
    East,
    SouthEast,
    South,
    SouthWest,
    West,
    NorthWest,
}

impl From<ResizeDirection> for CursorIcon {
    fn from(direction: ResizeDirection) -> Self {
        match direction {
            ResizeDirection::North => CursorIcon::NResize,
            ResizeDirection::NorthEast => CursorIcon::NeResize,
            ResizeDirection::East => CursorIcon::EResize,
            ResizeDirection::SouthEast => CursorIcon::SeResize,
            ResizeDirection::South => CursorIcon::SResize,
            ResizeDirection::SouthWest => CursorIcon::SwResize,
            ResizeDirection::West => CursorIcon::WResize,
            ResizeDirection::NorthWest => CursorIcon::NwResize,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UserAttention {
    Informational,
    Critical,
}

/// A token from the app or service the person just used, which lets a
/// Wayland window come forward.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ActivationToken(pub String);

/// A pointer picture the page drew, made once and shown as often as it is
/// asked for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CustomCursor(pub(super) super::backend::CustomCursor);

#[derive(Clone, Debug)]
pub enum WindowIcon {
    Rgba {
        rgba: Vec<u8>,
        width: u32,
        height: u32,
    },
    /// An icon resource of the executable, at `size` pixels square.
    #[cfg(target_os = "windows")]
    Resource { name: String, size: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WindowAnchor {
    Top,
    TopLeft,
    TopRight,
    Bottom,
    BottomLeft,
    BottomRight,
    Left,
    Right,
    Center,
}

/// Where an overlay floats above every window, `margin` logical pixels in
/// from the edges it is anchored to.
#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayPlacement {
    pub anchor: WindowAnchor,
    pub margin: u32,
}

#[derive(Clone, Debug)]
pub struct WindowAttributes {
    pub title: String,
    pub surface_size: Option<LogicalSize<f64>>,
    pub min_surface_size: Option<LogicalSize<f64>>,
    pub max_surface_size: Option<LogicalSize<f64>>,
    pub position: Option<Position>,
    pub maximized: bool,
    pub resizable: bool,
    pub decorations: bool,
    pub visible: bool,
    pub active: bool,
    pub transparent: bool,
    pub window_level: WindowLevel,
    pub icon: Option<WindowIcon>,
    /// The desktop entry the window belongs to.
    #[cfg(target_os = "linux")]
    pub app_id: Option<String>,
    #[cfg(target_os = "linux")]
    pub activation_token: Option<ActivationToken>,
    /// Names the window among the app's windows, so the compositor can put
    /// it back where it was.
    #[cfg(target_os = "linux")]
    pub tag: Option<String>,
    #[cfg(target_os = "linux")]
    pub overlay: Option<OverlayPlacement>,
    /// Lets the content run under a transparent, untitled titlebar.
    #[cfg(target_os = "macos")]
    pub titlebar_overlay: bool,
    #[cfg(target_os = "windows")]
    pub taskbar_icon: Option<WindowIcon>,
    #[cfg(target_os = "windows")]
    pub skip_taskbar: bool,
    /// Leaves out the bitmap Windows draws a window into, for windows that
    /// present through DirectComposition with transparency.
    #[cfg(target_os = "windows")]
    pub no_redirection_bitmap: bool,
}

impl Default for WindowAttributes {
    fn default() -> Self {
        Self {
            title: String::new(),
            surface_size: None,
            min_surface_size: None,
            max_surface_size: None,
            position: None,
            maximized: false,
            resizable: true,
            decorations: true,
            visible: true,
            active: true,
            transparent: false,
            window_level: WindowLevel::Normal,
            icon: None,
            #[cfg(target_os = "linux")]
            app_id: None,
            #[cfg(target_os = "linux")]
            activation_token: None,
            #[cfg(target_os = "linux")]
            tag: None,
            #[cfg(target_os = "linux")]
            overlay: None,
            #[cfg(target_os = "macos")]
            titlebar_overlay: false,
            #[cfg(target_os = "windows")]
            taskbar_icon: None,
            #[cfg(target_os = "windows")]
            skip_taskbar: false,
            #[cfg(target_os = "windows")]
            no_redirection_bitmap: false,
        }
    }
}
