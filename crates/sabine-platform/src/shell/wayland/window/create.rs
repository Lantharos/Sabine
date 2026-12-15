use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use dpi::Size;
use smithay_client_toolkit::globals::GlobalData;
use smithay_client_toolkit::shell::xdg::window::WindowDecorations;
use wayland_client::Proxy;
use wayland_client::protocol::wl_surface::WlSurface;

use crate::shell::{WindowAttributes, WindowIcon, WindowId};

use super::super::cursor::Image;
use super::super::protocols::FractionalScaleData;
use super::super::state::State;
use super::state::{Shell, WindowState};
use super::{Window, WindowShared};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

impl State {
    /// Creates the window and commits it, leaving the first configure to
    /// come.
    pub fn create_window(&mut self, attributes: WindowAttributes) -> Result<Window, String> {
        let id = WindowId(NEXT_ID.fetch_add(1, Ordering::Relaxed));
        let queue = self.context.queue.clone();
        let surface = self.context.compositor.create_surface(&queue);
        let mut state = match attributes.overlay {
            Some(placement) => {
                let size = attributes
                    .surface_size
                    .ok_or("an overlay needs a size")?
                    .cast::<u32>();
                self.overlay_state(id, surface.clone(), size, placement)?
            }
            None => self.toplevel_state(id, surface.clone(), &attributes),
        };
        if let (Some(viewporter), Some(fractional)) =
            (&self.protocols.viewporter, &self.protocols.fractional_scale)
        {
            state.viewport = Some(viewporter.get_viewport(&surface, &queue, GlobalData));
            state.fractional_scale =
                Some(fractional.get_fractional_scale(&surface, &queue, FractionalScaleData(id)));
        }
        state.transparent = attributes.transparent;
        state.reload_opaque_region(&self.context.compositor);
        if let Some(token) = attributes.activation_token
            && let Some(activation) = &self.context.activation
        {
            activation.activate::<State>(&surface, token.0);
        }
        surface.commit();
        let shared = Arc::new(WindowShared::new(state, self.context.clone()));
        self.surfaces.insert(surface.id(), id);
        self.windows.insert(id, shared.clone());
        Ok(Window::new(shared))
    }

    fn toplevel_state(
        &mut self,
        id: WindowId,
        surface: WlSurface,
        attributes: &WindowAttributes,
    ) -> WindowState {
        let decorations = match attributes.decorations {
            true => WindowDecorations::RequestServer,
            false => WindowDecorations::RequestClient,
        };
        let toplevel = self
            .xdg
            .create_window(surface, decorations, &self.context.queue);
        if let Some(app_id) = &attributes.app_id {
            toplevel.set_app_id(app_id);
        }
        if let Some(tag) = &attributes.tag
            && let Some(manager) = &self.protocols.toplevel_tag
        {
            manager.set_toplevel_tag(toplevel.xdg_toplevel(), tag.clone());
        }
        if attributes.maximized {
            toplevel.set_maximized();
        }
        let icon = attributes
            .icon
            .as_ref()
            .and_then(|icon| self.set_icon(&toplevel, icon));
        let mut state = WindowState::new(
            id,
            Shell::Toplevel {
                toplevel,
                frame: None,
                configure: None,
            },
        );
        state.icon = icon;
        state.decorate = attributes.decorations;
        state.app_id = attributes.app_id.clone();
        state.initial_size = attributes.surface_size.map(Size::from);
        state.min_size = attributes.min_surface_size.map(|size| size.cast());
        state.max_size = attributes.max_surface_size.map(|size| size.cast());
        state.set_title(&attributes.title);
        state.set_resizable(attributes.resizable);
        state
    }

    fn set_icon(
        &self,
        toplevel: &smithay_client_toolkit::shell::xdg::window::Window,
        icon: &WindowIcon,
    ) -> Option<Image> {
        let manager = self.protocols.toplevel_icon.as_ref()?;
        let WindowIcon::Rgba {
            rgba,
            width,
            height,
        } = icon;
        let image = Image::new(&self.shm, &self.context.queue, rgba, *width, *height)
            .inspect_err(|error| log::warn!("Can't upload the window icon: {error}"))
            .ok()?;
        let xdg_icon = manager.create_icon(&self.context.queue, GlobalData);
        xdg_icon.add_buffer(&image.buffer, 1);
        manager.set_icon(toplevel.xdg_toplevel(), Some(&xdg_icon));
        xdg_icon.destroy();
        Some(image)
    }
}
