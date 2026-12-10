#[cfg(not(windows))]
use crate::osr::control::SlotRelease;
use crate::osr::protocol::{OsrAccelFrame, OsrSurface};
#[cfg(not(windows))]
use crate::render::ImageId;

use crate::osr::host::native::OsrNativeHost;
#[cfg(not(windows))]
use crate::osr::host::types::SurfaceGeometry;

/// What became of an accelerated frame.
#[cfg(not(windows))]
enum Installed {
    /// The window needs a chrome redraw (e.g. synced resize commit).
    Window,
    /// The compositor shows it straight away without a chrome redraw.
    Subsurface,
    Rejected,
}

impl OsrNativeHost {
    /// Takes in an accelerated frame. Returns whether the window has to
    /// draw a frame to show it.
    #[cfg(windows)]
    pub(in crate::osr::host) fn update_accel_frame(&mut self, frame: OsrAccelFrame) -> bool {
        let _ = (OsrSurface::Main, frame);
        false
    }

    /// Takes in an accelerated frame. Returns whether the window has to
    /// draw a frame to show it.
    #[cfg(not(windows))]
    pub(in crate::osr::host) fn update_accel_frame(&mut self, frame: OsrAccelFrame) -> bool {
        let installed = self.install_accel_frame(&frame);
        if matches!(installed, Installed::Rejected) {
            return false;
        }
        self.note_accel_surface(&frame);
        matches!(installed, Installed::Window)
    }

    #[cfg(not(windows))]
    fn install_accel_frame(&mut self, frame: &OsrAccelFrame) -> Installed {
        let Some(writer) = self.control_writer.clone() else {
            return Installed::Rejected;
        };
        let release_slot = SlotRelease::new(writer, frame.slot_token);
        let geometry = accel_geometry(frame);
        if frame.surface == OsrSurface::Main && !self.fits_page(geometry) {
            drop(release_slot);
            self.note_rejected_main_frame(geometry.size());
            self.retry_resize_paint();
            return Installed::Rejected;
        }
        let image = self.image_id(&frame.surface);
        if image == ImageId::Main && self.holds_last_frame() {
            drop(release_slot);
            return Installed::Rejected;
        }
        #[cfg(target_os = "linux")]
        let presented = self.present_wayland_dmabuf(frame, &image, release_slot);
        #[cfg(target_os = "macos")]
        let presented = self.present_macos_iosurface(frame, &image, release_slot);
        if presented {
            return if image == ImageId::Main && self.pending_resize_paint.is_some() {
                Installed::Window
            } else {
                Installed::Subsurface
            };
        }
        Installed::Rejected
    }

    #[cfg(not(windows))]
    fn note_accel_surface(&mut self, frame: &OsrAccelFrame) {
        let geometry = accel_geometry(frame);
        let image = self.image_id(&frame.surface);
        if image == ImageId::Main {
            self.main_surface = Some(geometry);
            if self.page_ready() {
                self.finish_loading();
            }
            self.clear_pending_resize_paint();
        } else {
            self.place_overlay(&image, geometry);
        }
    }
}

#[cfg(not(windows))]
fn accel_geometry(frame: &OsrAccelFrame) -> SurfaceGeometry {
    SurfaceGeometry {
        x: frame.x,
        y: frame.y,
        width: frame.visible_width,
        height: frame.visible_height,
    }
}
