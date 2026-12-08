use std::sync::Arc;

use winit::window::Window;

use crate::osr::host::native::OsrNativeHost;
use crate::render::{GpuRenderer, ImageId, RendererError};

impl OsrNativeHost {
    /// Keeps the window's graphics device, with the frames it holds, while
    /// the window is gone, so the next window draws them right away.
    pub(in crate::osr::host) fn park_renderer(&mut self) {
        let Some(mut renderer) = self.renderer.take() else {
            return;
        };
        renderer.detach();
        if !renderer.has_image(&ImageId::Main) {
            self.main_surface = None;
        }
        self.parked_renderer = Some(renderer);
    }

    /// Whether the parked device holds frames for the next window.
    #[cfg(target_os = "linux")]
    pub(in crate::osr::host) fn holds_parked_frames(&self) -> bool {
        self.parked_renderer
            .as_ref()
            .is_some_and(GpuRenderer::holds_images)
    }

    /// Hands the parked device to `window`, if there is one.
    pub(in crate::osr::host) fn unpark_renderer(
        &mut self,
        window: Arc<dyn Window>,
    ) -> Option<Result<GpuRenderer, RendererError>> {
        let mut renderer = self.parked_renderer.take()?;
        Some(renderer.attach(window).map(|()| renderer))
    }
}
