use crate::osr::paint_rects::surface_rects;
use crate::osr::protocol::{OsrPaintBatch, OsrSurface};
#[cfg(not(target_os = "macos"))]
use crate::render::{BgraImage, ImageId};
#[cfg(target_os = "macos")]
use crate::render::{GpuRenderer, ImageId};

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
        #[cfg(not(target_os = "macos"))]
        {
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
            #[cfg(target_os = "linux")]
            let presented = {
                let pixels = surface.clone();
                self.present_wayland_software(&image, geometry, pixels)
            };
            #[cfg(windows)]
            let presented = {
                let pixels = surface.clone();
                self.present_windows_software(&image, geometry, &pixels)
            };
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
        #[cfg(target_os = "macos")]
        {
            let Some(renderer) = self.renderer.as_mut() else {
                return false;
            };
            if !paint_surface(renderer, &image, &batch) {
                return false;
            }
            self.place_overlay(&image, geometry);
            if batch.surface == OsrSurface::Main {
                self.main_surface = Some(geometry);
                if self.page_ready() {
                    self.finish_loading();
                }
                self.clear_pending_resize_paint();
            }
            true
        }
    }
}

#[cfg(target_os = "macos")]
fn paint_surface(renderer: &mut GpuRenderer, image: &ImageId, batch: &OsrPaintBatch) -> bool {
    surface_rects(&batch.rects, batch.width, batch.height).is_some_and(|rects| {
        renderer
            .write_bgra_rects(image, (batch.width, batch.height), &rects)
            .is_ok()
    })
}
