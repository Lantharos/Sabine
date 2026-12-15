use std::num::NonZeroU32;

use dpi::LogicalSize;
use sctk_adwaita::FrameConfig;
use smithay_client_toolkit::reexports::csd_frame::{
    DecorationsFrame, WindowState as ToplevelState,
};
use smithay_client_toolkit::shell::wlr_layer::LayerSurfaceConfigure;
use smithay_client_toolkit::shell::xdg::window::{DecorationMode, WindowConfigure};

use crate::shell::WindowId;

use super::super::state::State;
use super::state::{Frame, Shell, WindowState};

impl State {
    pub fn configure_toplevel(&mut self, id: WindowId, configure: WindowConfigure) {
        let Some(window) = self.windows.get(&id).cloned() else {
            return;
        };
        let mut state = window.lock();
        if let Some(initial) = state.initial_size.take() {
            state.size = initial.to_logical(state.scale);
            state.stateless_size = state.size;
        }
        self.reconcile_frame(&mut state, &configure);
        let size = state.configured_size(&configure);
        let Shell::Toplevel {
            frame,
            configure: last,
            ..
        } = &mut state.shell
        else {
            return;
        };
        if let Some(frame) = frame {
            frame.update_state(configure.state);
            frame.update_wm_capabilities(configure.capabilities);
        }
        let old = last.as_ref().map(|configure| configure.state);
        let suspended = configure.state.contains(ToplevelState::SUSPENDED);
        let needs_resize = old.is_none_or(|old| {
            !old.symmetric_difference(configure.state)
                .difference(ToplevelState::ACTIVATED | ToplevelState::SUSPENDED)
                .is_empty()
        });
        let occluded_changed =
            old.is_some_and(|old| old.contains(ToplevelState::SUSPENDED) != suspended);
        *last = Some(configure);
        if state.is_stateless() {
            state.stateless_size = size;
        }
        let resized = needs_resize || size != state.size;
        if resized {
            state.resize(size, &self.context.compositor);
        }
        drop(state);
        if occluded_changed {
            self.update(id).occluded = Some(suspended);
        }
        if resized {
            self.update(id).resized = true;
            window.request_redraw();
        }
    }

    fn reconcile_frame(&self, state: &mut WindowState, configure: &WindowConfigure) {
        let client_side = configure.decoration_mode == DecorationMode::Client;
        let decorate = state.decorate;
        let scale = state.scale;
        let title = state.title.clone();
        let Shell::Toplevel {
            toplevel, frame, ..
        } = &mut state.shell
        else {
            return;
        };
        if !client_side {
            *frame = None;
            return;
        }
        if frame.is_some() {
            return;
        }
        let Some(subcompositor) = &self.subcompositor else {
            return;
        };
        match Frame::new(
            toplevel,
            &self.shm,
            self.context.compositor.clone(),
            subcompositor.clone(),
            self.context.queue.clone(),
            FrameConfig::auto(),
        ) {
            Ok(mut created) => {
                created.set_title(title);
                created.set_scaling_factor(scale);
                created.set_hidden(!decorate);
                *frame = Some(Box::new(created));
            }
            Err(error) => log::warn!("No client-side decorations: {error}"),
        }
        let resizable = state.resizable;
        if let Some(frame) = state.frame_mut() {
            frame.set_resizable(resizable);
        }
    }

    pub fn configure_overlay(&mut self, id: WindowId, configure: LayerSurfaceConfigure) {
        let Some(window) = self.windows.get(&id).cloned() else {
            return;
        };
        let mut state = window.lock();
        if let Some(initial) = state.initial_size.take() {
            state.size = initial.to_logical(state.scale);
        }
        let (width, height) = configure.new_size;
        let size = LogicalSize::new(
            if width == 0 { state.size.width } else { width },
            if height == 0 {
                state.size.height
            } else {
                height
            },
        );
        let Shell::Overlay { configured, .. } = &mut state.shell else {
            return;
        };
        let initial = !std::mem::replace(configured, true);
        let resized = initial || size != state.size;
        if resized {
            state.resize(size, &self.context.compositor);
        }
        drop(state);
        if resized {
            self.update(id).resized = true;
            window.request_redraw();
        }
    }

    /// A new scale from the compositor. The fractional scale wins over the
    /// integer one of the outputs a surface is on, when both arrive.
    pub fn scale_changed(&mut self, id: WindowId, scale: f64, legacy: bool) {
        let Some(window) = self.windows.get(&id).cloned() else {
            return;
        };
        let mut state = window.lock();
        if legacy && state.fractional_scale.is_some() || state.scale == scale {
            return;
        }
        state.set_scale(scale);
        let size = state.size;
        state.resize(size, &self.context.compositor);
        state.apply_cursor(&self.context.connection);
        drop(state);
        let update = self.update(id);
        update.scale_changed = true;
        update.resized = true;
        window.request_redraw();
    }
}

impl WindowState {
    fn configured_size(&self, configure: &WindowConfigure) -> LogicalSize<u32> {
        let frame = self.visible_frame_for(configure);
        if let (Some(width), Some(height)) = configure.new_size {
            return match frame {
                Some(frame) => {
                    let (width, height) = frame.subtract_borders(width, height);
                    LogicalSize::new(
                        width.map_or(1, NonZeroU32::get),
                        height.map_or(1, NonZeroU32::get),
                    )
                }
                None => LogicalSize::new(width.get(), height.get()),
            };
        }
        let stateless =
            !(configure.is_maximized() || configure.is_fullscreen() || configure.is_tiled());
        let mut size = if stateless {
            self.stateless_size
        } else {
            self.size
        };
        let Some((bound_width, bound_height)) = configure.suggested_bounds else {
            return size;
        };
        let bounds = (NonZeroU32::new(bound_width), NonZeroU32::new(bound_height));
        let bounds = match frame {
            Some(frame) => {
                let one = NonZeroU32::MIN;
                let (width, height) =
                    frame.subtract_borders(bounds.0.unwrap_or(one), bounds.1.unwrap_or(one));
                (bounds.0.and(width), bounds.1.and(height))
            }
            None => bounds,
        };
        if let Some(width) = bounds.0 {
            size.width = size.width.min(width.get());
        }
        if let Some(height) = bounds.1 {
            size.height = size.height.min(height.get());
        }
        size
    }

    fn visible_frame_for(&self, configure: &WindowConfigure) -> Option<&Frame> {
        match &self.shell {
            Shell::Toplevel {
                frame: Some(frame), ..
            } if configure.decoration_mode == DecorationMode::Client && !frame.is_hidden() => {
                Some(frame)
            }
            _ => None,
        }
    }
}
