use std::sync::Weak;

use dpi::{LogicalSize, PhysicalSize, Size};
use sctk_adwaita::AdwaitaFrame;
use smithay_client_toolkit::compositor::{CompositorState, Region};
use smithay_client_toolkit::reexports::csd_frame::DecorationsFrame;
use smithay_client_toolkit::reexports::csd_frame::WindowState as ToplevelState;
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::LayerSurface;
use smithay_client_toolkit::shell::xdg::XdgSurface;
use smithay_client_toolkit::shell::xdg::window::{
    DecorationMode, Window as Toplevel, WindowConfigure,
};
use wayland_client::Connection;
use wayland_client::protocol::wl_pointer::WlPointer;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_protocols::wp::fractional_scale::v1::client::wp_fractional_scale_v1::WpFractionalScaleV1;
use wayland_protocols::wp::pointer_constraints::zv1::client::zwp_locked_pointer_v1::ZwpLockedPointerV1;
use wayland_protocols::wp::text_input::zv3::client::zwp_text_input_v3::ZwpTextInputV3;
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;

use crate::shell::{CursorIcon, ImeState, WindowId};

use super::super::cursor::{self, Cursor, Image, Pointer};
use super::super::state::State;

pub(in super::super) type Frame = AdwaitaFrame<State>;

const MIN_SIZE: LogicalSize<u32> = LogicalSize::new(2, 1);

pub(in super::super) enum Shell {
    Toplevel {
        toplevel: Toplevel,
        frame: Option<Box<Frame>>,
        configure: Option<WindowConfigure>,
    },
    Overlay {
        layer: LayerSurface,
        configured: bool,
    },
}

pub(in super::super) struct WindowState {
    pub id: WindowId,
    pub viewport: Option<WpViewport>,
    pub fractional_scale: Option<WpFractionalScaleV1>,
    pub shell: Shell,
    pub scale: f64,
    pub size: LogicalSize<u32>,
    pub initial_size: Option<Size>,
    pub stateless_size: LogicalSize<u32>,
    pub min_size: Option<LogicalSize<u32>>,
    pub max_size: Option<LogicalSize<u32>>,
    pub resizable: bool,
    pub decorate: bool,
    pub transparent: bool,
    pub title: String,
    pub app_id: Option<String>,
    pub cursor: Cursor,
    pub cursor_visible: bool,
    pub pointers: Vec<Weak<Pointer>>,
    pub lock_cursor: bool,
    pub locked_pointers: Vec<(WlPointer, ZwpLockedPointerV1)>,
    pub text_inputs: Vec<ZwpTextInputV3>,
    pub ime: Option<ImeState>,
    pub attention_requested: bool,
    pub touch_down: Option<(WlSeat, u32)>,
    pub icon: Option<Image>,
}

impl WindowState {
    pub fn new(id: WindowId, shell: Shell) -> Self {
        Self {
            id,
            viewport: None,
            fractional_scale: None,
            shell,
            scale: 1.0,
            size: LogicalSize::new(800, 600),
            initial_size: None,
            stateless_size: LogicalSize::new(800, 600),
            min_size: None,
            max_size: None,
            resizable: true,
            decorate: true,
            transparent: false,
            title: String::new(),
            app_id: None,
            cursor: Cursor::Named(CursorIcon::Default),
            cursor_visible: true,
            pointers: Vec::new(),
            lock_cursor: false,
            locked_pointers: Vec::new(),
            text_inputs: Vec::new(),
            ime: None,
            attention_requested: false,
            touch_down: None,
            icon: None,
        }
    }

    pub fn surface(&self) -> &WlSurface {
        match &self.shell {
            Shell::Toplevel { toplevel, .. } => toplevel.wl_surface(),
            Shell::Overlay { layer, .. } => layer.wl_surface(),
        }
    }

    pub fn toplevel(&self) -> Option<&Toplevel> {
        match &self.shell {
            Shell::Toplevel { toplevel, .. } => Some(toplevel),
            Shell::Overlay { .. } => None,
        }
    }

    pub fn configure(&self) -> Option<&WindowConfigure> {
        match &self.shell {
            Shell::Toplevel { configure, .. } => configure.as_ref(),
            Shell::Overlay { .. } => None,
        }
    }

    pub fn frame_mut(&mut self) -> Option<&mut Frame> {
        match &mut self.shell {
            Shell::Toplevel {
                frame: Some(frame), ..
            } => Some(frame),
            _ => None,
        }
    }

    pub fn is_configured(&self) -> bool {
        match &self.shell {
            Shell::Toplevel { configure, .. } => configure.is_some(),
            Shell::Overlay { configured, .. } => *configured,
        }
    }

    pub fn has_state(&self, state: ToplevelState) -> bool {
        self.configure()
            .is_some_and(|configure| configure.state.contains(state))
    }

    fn visible_frame(&self) -> Option<&Frame> {
        match &self.shell {
            Shell::Toplevel {
                frame: Some(frame),
                configure: Some(configure),
                ..
            } if configure.decoration_mode == DecorationMode::Client && !frame.is_hidden() => {
                Some(frame)
            }
            _ => None,
        }
    }

    pub fn surface_size(&self) -> PhysicalSize<u32> {
        self.size.to_physical(self.scale)
    }

    pub fn resize(&mut self, size: LogicalSize<u32>, compositor: &CompositorState) {
        self.size = size;
        if let Some(frame) = self.frame_mut()
            && let (Some(width), Some(height)) = (
                std::num::NonZeroU32::new(size.width),
                std::num::NonZeroU32::new(size.height),
            )
        {
            frame.resize(width, height);
        }
        let ((x, y), (width, height)) = match self.visible_frame() {
            Some(frame) => (frame.location(), frame.add_borders(size.width, size.height)),
            None => ((0, 0), (size.width, size.height)),
        };
        match &self.shell {
            Shell::Toplevel { toplevel, .. } => {
                toplevel
                    .xdg_surface()
                    .set_window_geometry(x, y, width as i32, height as i32);
            }
            Shell::Overlay { layer, .. } => layer.set_size(size.width, size.height),
        }
        if let Some(viewport) = &self.viewport {
            viewport.set_destination(size.width as i32, size.height as i32);
        }
        self.reload_opaque_region(compositor);
        self.reload_size_limits();
    }

    pub fn reload_opaque_region(&self, compositor: &CompositorState) {
        if self.transparent {
            self.surface().set_opaque_region(None);
            return;
        }
        let Ok(region) = Region::new(compositor) else {
            return;
        };
        region.add(0, 0, self.size.width as i32, self.size.height as i32);
        self.surface().set_opaque_region(Some(region.wl_region()));
    }

    pub fn reload_size_limits(&self) {
        let (min, max) = if self.resizable {
            (self.min_size.unwrap_or(MIN_SIZE), self.max_size)
        } else {
            (self.size, Some(self.size))
        };
        let outer = |size: LogicalSize<u32>| match self.visible_frame() {
            Some(frame) => frame.add_borders(size.width, size.height),
            None => (size.width, size.height),
        };
        if let Some(toplevel) = self.toplevel() {
            toplevel.set_min_size(Some(outer(min)));
            toplevel.set_max_size(max.map(outer));
        }
    }

    pub fn set_scale(&mut self, scale: f64) {
        self.scale = scale;
        if self.viewport.is_none() {
            self.surface().set_buffer_scale(scale as i32);
        }
        if let Some(frame) = self.frame_mut() {
            frame.set_scaling_factor(scale);
        }
    }

    pub fn set_resizable(&mut self, resizable: bool) {
        self.resizable = resizable;
        if let Some(frame) = self.frame_mut() {
            frame.set_resizable(resizable);
        }
        self.reload_size_limits();
    }

    pub fn set_title(&mut self, title: &str) {
        let mut end = title.len().min(1024);
        while !title.is_char_boundary(end) {
            end -= 1;
        }
        let title = &title[..end];
        self.title = title.to_owned();
        if let Some(frame) = self.frame_mut() {
            frame.set_title(title);
        }
        if let Some(toplevel) = self.toplevel() {
            toplevel.set_title(title);
        }
    }

    pub fn apply_cursor(&mut self, connection: &Connection) {
        self.pointers.retain(|pointer| pointer.strong_count() > 0);
        for pointer in self.pointers.iter().filter_map(Weak::upgrade) {
            self.apply_cursor_to(&pointer, connection);
        }
    }

    pub fn apply_cursor_to(&self, pointer: &Pointer, connection: &Connection) {
        let cursor = self.cursor_visible.then_some(&self.cursor);
        cursor::apply(pointer, connection, cursor, self.scale);
    }

    pub fn frame_is_dirty(&mut self) -> bool {
        self.frame_mut()
            .is_some_and(|frame| !frame.is_hidden() && frame.is_dirty())
    }

    pub fn refresh_frame(&mut self) -> bool {
        self.frame_mut()
            .is_some_and(|frame| !frame.is_hidden() && frame.is_dirty() && frame.draw())
    }
}

impl Drop for WindowState {
    fn drop(&mut self) {
        for (_, locked) in self.locked_pointers.drain(..) {
            locked.destroy();
        }
        if let Some(viewport) = self.viewport.take() {
            viewport.destroy();
        }
        if let Some(scale) = self.fractional_scale.take() {
            scale.destroy();
        }
    }
}
