use dpi::{PhysicalPosition, PhysicalSize};

use super::{DndAction, DragData, DragId, KeyEvent, ModifiersState, Theme};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ElementState {
    Pressed,
    Released,
}

impl ElementState {
    pub fn is_pressed(self) -> bool {
        self == Self::Pressed
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Back,
    Forward,
    Other(u16),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MouseScrollDelta {
    /// Lines and rows, from a wheel that turns in steps.
    LineDelta(f32, f32),
    PixelDelta(PhysicalPosition<f64>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FingerId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Force {
    Calibrated { force: f64, max_possible_force: f64 },
    Normalized(f64),
}

impl Force {
    pub fn normalized(self) -> f64 {
        match self {
            Force::Calibrated {
                force,
                max_possible_force,
            } => force / max_possible_force,
            Force::Normalized(force) => force,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TabletToolKind {
    Pen,
    Eraser,
    Brush,
    Pencil,
    Airbrush,
    Finger,
    Mouse,
    Lens,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TabletToolButton {
    Contact,
    Barrel,
    Other(u16),
}

impl TabletToolButton {
    /// The mouse button a pen's button stands for.
    pub fn mouse_button(self) -> Option<MouseButton> {
        Some(match self {
            TabletToolButton::Contact => MouseButton::Left,
            TabletToolButton::Barrel => MouseButton::Right,
            TabletToolButton::Other(1) => MouseButton::Middle,
            TabletToolButton::Other(3) => MouseButton::Back,
            TabletToolButton::Other(4) => MouseButton::Forward,
            TabletToolButton::Other(_) => return None,
        })
    }
}

/// How far a pen leans, in degrees from upright along each axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TabletToolTilt {
    pub x: i8,
    pub y: i8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TabletToolData {
    pub force: Option<Force>,
    pub tilt: Option<TabletToolTilt>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PointerSource {
    Mouse,
    Touch {
        finger_id: FingerId,
        force: Option<Force>,
    },
    TabletTool {
        kind: TabletToolKind,
        data: TabletToolData,
    },
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PointerKind {
    Mouse,
    Touch(FingerId),
    TabletTool(TabletToolKind),
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ButtonSource {
    Mouse(MouseButton),
    Touch {
        finger_id: FingerId,
        force: Option<Force>,
    },
    TabletTool {
        kind: TabletToolKind,
        button: TabletToolButton,
        data: TabletToolData,
    },
    Unknown(u16),
}

impl ButtonSource {
    /// The mouse button a press amounts to, with a touch counting as the
    /// left button.
    pub fn mouse_button(self) -> Option<MouseButton> {
        match self {
            ButtonSource::Mouse(button) => Some(button),
            ButtonSource::Touch { .. } => Some(MouseButton::Left),
            ButtonSource::TabletTool { button, .. } => button.mouse_button(),
            ButtonSource::Unknown(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ime {
    Enabled,
    /// Text being composed, with the selected byte range in it.
    Preedit(String, Option<(usize, usize)>),
    Commit(String),
    DeleteSurrounding {
        before_bytes: usize,
        after_bytes: usize,
    },
    Disabled,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WindowEvent {
    SurfaceResized(PhysicalSize<u32>),
    Moved(PhysicalPosition<i32>),
    CloseRequested,
    Destroyed,
    Focused(bool),
    Occluded(bool),
    ScaleFactorChanged {
        scale_factor: f64,
    },
    ThemeChanged(Theme),
    RedrawRequested,
    ModifiersChanged(ModifiersState),
    KeyboardInput(KeyEvent),
    Ime(Ime),
    PointerMoved {
        position: PhysicalPosition<f64>,
        primary: bool,
        source: PointerSource,
    },
    PointerEntered {
        position: PhysicalPosition<f64>,
        primary: bool,
        kind: PointerKind,
    },
    PointerLeft {
        position: Option<PhysicalPosition<f64>>,
        primary: bool,
        kind: PointerKind,
    },
    PointerButton {
        state: ElementState,
        position: PhysicalPosition<f64>,
        primary: bool,
        button: ButtonSource,
    },
    MouseWheel {
        delta: MouseScrollDelta,
    },
    PinchGesture {
        delta: f64,
    },
    /// Counterclockwise, in degrees.
    RotationGesture {
        delta: f32,
    },
    DragEntered {
        id: DragId,
        position: Option<PhysicalPosition<f64>>,
    },
    DragPosition {
        id: DragId,
        position: PhysicalPosition<f64>,
    },
    DragData {
        id: DragId,
        data: DragData,
    },
    DragDropped {
        id: DragId,
    },
    DragLeft {
        id: DragId,
    },
    OutgoingDragDropped {
        id: DragId,
        action: Option<DndAction>,
    },
    OutgoingDragCanceled {
        id: DragId,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DeviceEvent {
    /// Unaccelerated pointer movement, as a locked pointer reports it.
    PointerMotion { delta: (f64, f64) },
}
