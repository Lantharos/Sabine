use ::winit::event as winit_event;
use ::winit::keyboard as winit_keyboard;
use ::winit::platform::scancode::PhysicalKeyExtScancode;

#[cfg(target_os = "linux")]
use crate::shell::WindowAnchor;
use crate::shell::{
    ButtonSource, DndAction, ElementState, FingerId, Force, Ime, Key, KeyEvent, ModifiersState,
    MouseButton, MouseScrollDelta, PointerKind, PointerSource, TabletToolButton, TabletToolData,
    TabletToolKind, TabletToolTilt, Theme, WindowEvent, WindowId,
};

use super::dnd;

/// The event as Sabine sees it, or `None` for what Sabine doesn't use.
pub(super) fn window_event(event: winit_event::WindowEvent) -> Option<WindowEvent> {
    use winit_event::WindowEvent as W;
    Some(match event {
        W::SurfaceResized(size) => WindowEvent::SurfaceResized(size),
        W::Moved(position) => WindowEvent::Moved(position),
        W::CloseRequested => WindowEvent::CloseRequested,
        W::Destroyed => WindowEvent::Destroyed,
        W::Focused(focused) => WindowEvent::Focused(focused),
        W::Occluded(occluded) => WindowEvent::Occluded(occluded),
        W::ScaleFactorChanged { scale_factor, .. } => {
            WindowEvent::ScaleFactorChanged { scale_factor }
        }
        W::ThemeChanged(theme) => WindowEvent::ThemeChanged(self::theme(theme)),
        W::RedrawRequested => WindowEvent::RedrawRequested,
        W::ModifiersChanged(modifiers) => {
            WindowEvent::ModifiersChanged(self::modifiers(modifiers.state()))
        }
        W::KeyboardInput {
            event,
            is_synthetic: false,
            ..
        } => WindowEvent::KeyboardInput(key_event(event)),
        W::Ime(ime) => WindowEvent::Ime(self::ime(ime)),
        W::PointerMoved {
            position,
            primary,
            source,
            ..
        } => WindowEvent::PointerMoved {
            position,
            primary,
            source: pointer_source(source),
        },
        W::PointerEntered {
            position,
            primary,
            kind,
            ..
        } => WindowEvent::PointerEntered {
            position,
            primary,
            kind: pointer_kind(kind),
        },
        W::PointerLeft {
            position,
            primary,
            kind,
            ..
        } => WindowEvent::PointerLeft {
            position,
            primary,
            kind: pointer_kind(kind),
        },
        W::PointerButton {
            state,
            position,
            primary,
            button,
            ..
        } => WindowEvent::PointerButton {
            state: element_state(state),
            position,
            primary,
            button: button_source(button),
        },
        W::MouseWheel { delta, .. } => WindowEvent::MouseWheel {
            delta: match delta {
                winit_event::MouseScrollDelta::LineDelta(x, y) => MouseScrollDelta::LineDelta(x, y),
                winit_event::MouseScrollDelta::PixelDelta(delta) => {
                    MouseScrollDelta::PixelDelta(delta)
                }
                _ => return None,
            },
        },
        W::PinchGesture { delta, .. } => WindowEvent::PinchGesture { delta },
        W::RotationGesture { delta, .. } => WindowEvent::RotationGesture { delta },
        W::DragEntered { id, position } => WindowEvent::DragEntered {
            id: dnd::drag_id(id),
            position,
        },
        W::DragPosition { id, position, .. } => WindowEvent::DragPosition {
            id: dnd::drag_id(id),
            position,
        },
        W::DataTransferReceived { id, value, .. } => WindowEvent::DragData {
            id: dnd::drag_id(id),
            data: dnd::drag_data(value.as_ref())?,
        },
        W::DragDropped { id, .. } => WindowEvent::DragDropped {
            id: dnd::drag_id(id),
        },
        W::DragLeft { id } => WindowEvent::DragLeft {
            id: dnd::drag_id(id),
        },
        W::OutgoingDragDropped { id, action } => WindowEvent::OutgoingDragDropped {
            id: dnd::drag_id(id),
            action: action.and_then(dnd_action),
        },
        W::OutgoingDragCanceled { id } => WindowEvent::OutgoingDragCanceled {
            id: dnd::drag_id(id),
        },
        _ => return None,
    })
}

pub(super) fn window_id(id: ::winit::window::WindowId) -> WindowId {
    WindowId(id.into_raw() as u64)
}

pub(super) fn theme(theme: ::winit::window::Theme) -> Theme {
    match theme {
        ::winit::window::Theme::Light => Theme::Light,
        ::winit::window::Theme::Dark => Theme::Dark,
    }
}

pub(super) fn dnd_action(action: ::winit::event_loop::DndAction) -> Option<DndAction> {
    use ::winit::event_loop::DndAction as D;
    match action {
        D::Copy => Some(DndAction::Copy),
        D::Move => Some(DndAction::Move),
        D::Link => Some(DndAction::Link),
        _ => None,
    }
}

pub(super) fn winit_dnd_action(action: DndAction) -> ::winit::event_loop::DndAction {
    use ::winit::event_loop::DndAction as D;
    match action {
        DndAction::Copy => D::Copy,
        DndAction::Move => D::Move,
        DndAction::Link => D::Link,
    }
}

#[cfg(target_os = "linux")]
pub(super) fn winit_anchor(anchor: WindowAnchor) -> ::winit::window::WindowAnchor {
    use ::winit::window::WindowAnchor as A;
    match anchor {
        WindowAnchor::Top => A::Top,
        WindowAnchor::TopLeft => A::TopLeft,
        WindowAnchor::TopRight => A::TopRight,
        WindowAnchor::Bottom => A::Bottom,
        WindowAnchor::BottomLeft => A::BottomLeft,
        WindowAnchor::BottomRight => A::BottomRight,
        WindowAnchor::Left => A::Left,
        WindowAnchor::Right => A::Right,
        WindowAnchor::Center => A::Center,
    }
}

fn element_state(state: winit_event::ElementState) -> ElementState {
    match state {
        winit_event::ElementState::Pressed => ElementState::Pressed,
        winit_event::ElementState::Released => ElementState::Released,
    }
}

fn modifiers(state: winit_keyboard::ModifiersState) -> ModifiersState {
    ModifiersState {
        shift: state.shift_key(),
        control: state.control_key(),
        alt: state.alt_key(),
        meta: state.meta_key(),
    }
}

fn key_event(event: winit_event::KeyEvent) -> KeyEvent {
    let (code, scancode) = match event.physical_key {
        winit_keyboard::PhysicalKey::Code(code) => (Some(code), event.physical_key.to_scancode()),
        winit_keyboard::PhysicalKey::Unidentified(_) => (None, event.physical_key.to_scancode()),
    };
    KeyEvent {
        logical_key: match event.logical_key {
            winit_keyboard::Key::Named(named) => Key::Named(named),
            winit_keyboard::Key::Character(text) => Key::Character(text),
            winit_keyboard::Key::Dead(dead) => Key::Dead(dead),
            winit_keyboard::Key::Unidentified(_) => Key::Unidentified,
        },
        code,
        scancode,
        text: event.text,
        state: element_state(event.state),
        repeat: event.repeat,
    }
}

fn ime(ime: winit_event::Ime) -> Ime {
    match ime {
        winit_event::Ime::Enabled => Ime::Enabled,
        winit_event::Ime::Preedit(text, selection) => Ime::Preedit(text, selection),
        winit_event::Ime::Commit(text) => Ime::Commit(text),
        winit_event::Ime::DeleteSurrounding {
            before_bytes,
            after_bytes,
        } => Ime::DeleteSurrounding {
            before_bytes,
            after_bytes,
        },
        winit_event::Ime::Disabled => Ime::Disabled,
    }
}

fn mouse_button(button: winit_event::MouseButton) -> MouseButton {
    use winit_event::MouseButton as B;
    match button {
        B::Left => MouseButton::Left,
        B::Right => MouseButton::Right,
        B::Middle => MouseButton::Middle,
        B::Back => MouseButton::Back,
        B::Forward => MouseButton::Forward,
        other => MouseButton::Other(other as u16),
    }
}

fn finger(finger: winit_event::FingerId) -> FingerId {
    FingerId(finger.into_raw() as u64)
}

fn force(force: winit_event::Force) -> Force {
    match force {
        winit_event::Force::Calibrated {
            force,
            max_possible_force,
        } => Force::Calibrated {
            force,
            max_possible_force,
        },
        winit_event::Force::Normalized(force) => Force::Normalized(force),
    }
}

fn tool_kind(kind: winit_event::TabletToolKind) -> TabletToolKind {
    use winit_event::TabletToolKind as K;
    match kind {
        K::Pen => TabletToolKind::Pen,
        K::Eraser => TabletToolKind::Eraser,
        K::Brush => TabletToolKind::Brush,
        K::Pencil => TabletToolKind::Pencil,
        K::Airbrush => TabletToolKind::Airbrush,
        K::Finger => TabletToolKind::Finger,
        K::Mouse => TabletToolKind::Mouse,
        K::Lens => TabletToolKind::Lens,
        _ => TabletToolKind::Pen,
    }
}

fn tool_data(data: winit_event::TabletToolData) -> TabletToolData {
    TabletToolData {
        force: data.force.map(force),
        tilt: data.tilt().map(|tilt| TabletToolTilt {
            x: tilt.x,
            y: tilt.y,
        }),
    }
}

fn pointer_source(source: winit_event::PointerSource) -> PointerSource {
    match source {
        winit_event::PointerSource::Mouse => PointerSource::Mouse,
        winit_event::PointerSource::Touch {
            finger_id,
            force: touch_force,
        } => PointerSource::Touch {
            finger_id: finger(finger_id),
            force: touch_force.map(force),
        },
        winit_event::PointerSource::TabletTool { kind, data } => PointerSource::TabletTool {
            kind: tool_kind(kind),
            data: tool_data(data),
        },
        _ => PointerSource::Unknown,
    }
}

fn pointer_kind(kind: winit_event::PointerKind) -> PointerKind {
    match kind {
        winit_event::PointerKind::Mouse => PointerKind::Mouse,
        winit_event::PointerKind::Touch(finger_id) => PointerKind::Touch(finger(finger_id)),
        winit_event::PointerKind::TabletTool(kind) => PointerKind::TabletTool(tool_kind(kind)),
        _ => PointerKind::Unknown,
    }
}

fn button_source(button: winit_event::ButtonSource) -> ButtonSource {
    match button {
        winit_event::ButtonSource::Mouse(button) => ButtonSource::Mouse(mouse_button(button)),
        winit_event::ButtonSource::Touch {
            finger_id,
            force: touch_force,
        } => ButtonSource::Touch {
            finger_id: finger(finger_id),
            force: touch_force.map(force),
        },
        winit_event::ButtonSource::TabletTool { kind, button, data } => ButtonSource::TabletTool {
            kind: tool_kind(kind),
            button: match button {
                winit_event::TabletToolButton::Contact => TabletToolButton::Contact,
                winit_event::TabletToolButton::Barrel => TabletToolButton::Barrel,
                winit_event::TabletToolButton::Other(other) => TabletToolButton::Other(other),
            },
            data: tool_data(data),
        },
        winit_event::ButtonSource::Unknown(code) => ButtonSource::Unknown(code),
        _ => ButtonSource::Unknown(0),
    }
}
