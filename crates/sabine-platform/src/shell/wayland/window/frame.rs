use std::time::Duration;

use smithay_client_toolkit::reexports::csd_frame::{
    CursorIcon, DecorationsFrame, FrameAction, FrameClick, ResizeEdge,
};
use smithay_client_toolkit::seat::pointer::{PointerEvent, PointerEventKind};
use wayland_client::Proxy;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_protocols::xdg::shell::client::xdg_toplevel::ResizeEdge as XdgResizeEdge;

use crate::shell::WindowId;

use super::super::cursor::Pointer;
use super::super::state::State;

const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;

impl State {
    /// A pointer over the client-side frame drawn around a window.
    pub fn frame_pointer(
        &mut self,
        id: WindowId,
        seat: &WlSeat,
        pointer: &Pointer,
        event: &PointerEvent,
    ) {
        match event.kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                if let Some(icon) = self.frame_hover(id, &event.surface, event.position)
                    && pointer.set_cursor(&self.context.connection, icon).is_err()
                {
                    log::warn!("No cursor named {icon} in the theme");
                }
            }
            PointerEventKind::Leave { .. } => self.frame_left(id),
            PointerEventKind::Press {
                button,
                time,
                serial,
            }
            | PointerEventKind::Release {
                button,
                time,
                serial,
            } => {
                let click = match button {
                    BTN_LEFT => FrameClick::Normal,
                    BTN_RIGHT => FrameClick::Alternate,
                    _ => return,
                };
                let pressed = matches!(event.kind, PointerEventKind::Press { .. });
                self.frame_click(id, seat, serial, time, click, pressed);
            }
            PointerEventKind::Axis { .. } => {}
        }
    }

    pub fn frame_hover(
        &self,
        id: WindowId,
        surface: &WlSurface,
        (x, y): (f64, f64),
    ) -> Option<CursorIcon> {
        let mut state = self.windows.get(&id)?.lock();
        state
            .frame_mut()?
            .click_point_moved(Duration::ZERO, &surface.id(), x, y)
    }

    pub fn frame_left(&self, id: WindowId) {
        if let Some(window) = self.windows.get(&id)
            && let Some(frame) = window.lock().frame_mut()
        {
            frame.click_point_left();
        }
    }

    pub fn frame_click(
        &mut self,
        id: WindowId,
        seat: &WlSeat,
        serial: u32,
        time: u32,
        click: FrameClick,
        pressed: bool,
    ) {
        let Some(window) = self.windows.get(&id).cloned() else {
            return;
        };
        let mut state = window.lock();
        let timestamp = Duration::from_millis(u64::from(time));
        let Some(action) = state
            .frame_mut()
            .and_then(|frame| frame.on_click(timestamp, click, pressed))
        else {
            return;
        };
        let Some(toplevel) = state.toplevel() else {
            return;
        };
        match action {
            FrameAction::Close => {
                drop(state);
                self.update(id).close = true;
            }
            FrameAction::Minimize => toplevel.set_minimized(),
            FrameAction::Maximize => toplevel.set_maximized(),
            FrameAction::UnMaximize => toplevel.unset_maximized(),
            FrameAction::Move => toplevel.move_(seat, serial),
            FrameAction::ShowMenu(x, y) => toplevel.show_window_menu(seat, serial, (x, y)),
            FrameAction::Resize(edge) => {
                if let Some(edge) = resize_edge(edge) {
                    toplevel.resize(seat, serial, edge);
                }
            }
            _ => {}
        }
    }
}

fn resize_edge(edge: ResizeEdge) -> Option<XdgResizeEdge> {
    Some(match edge {
        ResizeEdge::Top => XdgResizeEdge::Top,
        ResizeEdge::Bottom => XdgResizeEdge::Bottom,
        ResizeEdge::Left => XdgResizeEdge::Left,
        ResizeEdge::TopLeft => XdgResizeEdge::TopLeft,
        ResizeEdge::BottomLeft => XdgResizeEdge::BottomLeft,
        ResizeEdge::Right => XdgResizeEdge::Right,
        ResizeEdge::TopRight => XdgResizeEdge::TopRight,
        ResizeEdge::BottomRight => XdgResizeEdge::BottomRight,
        _ => return None,
    })
}
