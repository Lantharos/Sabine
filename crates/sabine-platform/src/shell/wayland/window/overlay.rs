use dpi::LogicalSize;
use smithay_client_toolkit::compositor::Region;
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerShell};
use wayland_client::protocol::wl_surface::WlSurface;

use crate::shell::{OverlayPlacement, WindowAnchor, WindowId};

use super::super::state::State;
use super::state::{Shell, WindowState};

const NAMESPACE: &str = "sabine-overlay";

impl State {
    /// A surface above every window that never takes input, on the layer
    /// shell bound the first time one is asked for.
    pub(super) fn overlay_state(
        &mut self,
        id: WindowId,
        surface: WlSurface,
        size: LogicalSize<u32>,
        placement: OverlayPlacement,
    ) -> Result<WindowState, String> {
        if size.width == 0 || size.height == 0 {
            return Err("an overlay needs a size that isn't zero".to_owned());
        }
        if self.layer_shell.is_none() {
            let shell = LayerShell::bind(&self.globals, &self.context.queue)
                .map_err(|error| error.to_string())?;
            self.layer_shell = Some(shell);
        }
        let shell = self.layer_shell.as_ref().expect("bound above");
        let no_input = Region::new(&*self.context.compositor).map_err(|error| error.to_string())?;
        surface.set_input_region(Some(no_input.wl_region()));
        let layer = shell.create_layer_surface(
            &self.context.queue,
            surface,
            Layer::Overlay,
            Some(NAMESPACE),
            None,
        );
        let margin = placement.margin as i32;
        layer.set_size(size.width, size.height);
        layer.set_anchor(anchor(placement.anchor));
        layer.set_margin(margin, margin, margin, margin);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.set_exclusive_zone(-1);
        let mut state = WindowState::new(
            id,
            Shell::Overlay {
                layer,
                configured: false,
            },
        );
        state.size = size;
        Ok(state)
    }
}

fn anchor(anchor: WindowAnchor) -> Anchor {
    match anchor {
        WindowAnchor::Top => Anchor::TOP,
        WindowAnchor::Bottom => Anchor::BOTTOM,
        WindowAnchor::Left => Anchor::LEFT,
        WindowAnchor::Right => Anchor::RIGHT,
        WindowAnchor::TopLeft => Anchor::TOP | Anchor::LEFT,
        WindowAnchor::TopRight => Anchor::TOP | Anchor::RIGHT,
        WindowAnchor::BottomLeft => Anchor::BOTTOM | Anchor::LEFT,
        WindowAnchor::BottomRight => Anchor::BOTTOM | Anchor::RIGHT,
        WindowAnchor::Center => Anchor::empty(),
    }
}
