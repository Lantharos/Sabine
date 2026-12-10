use crate::osr::paint_rects::surface_rects;
use crate::osr::protocol::{OsrPaintBatch, OsrSurface};
use crate::render::{BgraImage, ImageId};

use crate::osr::host::native::OsrNativeHost;
use crate::osr::host::types::SurfaceGeometry;

impl OsrNativeHost {
    pub(in crate::osr::host) fn main_surface_ready(&self) -> bool {
        self.page_ready() && self.main_surface.is_some()
    }

    pub(in crate::osr::host) fn accepts_paint(&self) -> bool {
        (self.config.visible || self.config.lifecycle.retain_hidden_frame) && !self.occluded
    }

    pub(in crate::osr::host) fn update_paint_batch(&mut self, batch: OsrPaintBatch) -> bool {
        if batch.rects.is_empty() {
            return false;
        }
        let geometry = SurfaceGeometry {
            x: batch.x,
            y: batch.y,
            width: batch.width,
            height: batch.height,
        };
        if batch.surface == OsrSurface::Main && !self.fits_page(geometry) {
            self.note_rejected_main_frame(geometry.size());
            self.retry_resize_paint();
            return false;
        }
        let image = self.image_id(&batch.surface);
        if image == ImageId::Main && self.holds_last_frame() {
            return false;
        }
        let Some(rects) = surface_rects(&batch.rects, batch.width, batch.height) else {
            return false;
        };
        let surface = self
            .software_surfaces
            .entry(image.clone())
            .or_insert_with(|| BgraImage::new(batch.width, batch.height));
        if !surface.apply_rects((batch.width, batch.height), &rects) {
            return false;
        }
        let pixels = surface.clone();
        #[cfg(target_os = "linux")]
        let presented = self.present_wayland_software(&image, geometry, pixels);
        #[cfg(windows)]
        let presented = self.present_windows_software(&image, geometry, &pixels);
        #[cfg(target_os = "macos")]
        let presented = self.present_macos_software(&image, geometry, &pixels);
        if !presented {
            return false;
        }
        let needs_redraw = image == ImageId::Main && self.pending_resize_paint.is_some();
        self.place_overlay(&image, geometry);
        if batch.surface == OsrSurface::Main {
            self.main_surface = Some(geometry);
            if self.page_ready() {
                self.finish_loading();
            }
            self.clear_pending_resize_paint();
        }
        needs_redraw
    }
}
