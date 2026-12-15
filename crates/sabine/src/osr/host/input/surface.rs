use sabine_platform::shell::dpi::PhysicalSize;

use crate::bridge::FOCUSED_LINE;
use crate::osr::host::native::OsrNativeHost;

impl OsrNativeHost {
    pub(in crate::osr::host) fn surface_resized(&mut self, size: PhysicalSize<u32>) {
        self.sync_active_frame_rate();
        // A minimized window on Windows keeps a client area of its caption
        // bar's size (160x28) when its frame is drawn by the app, not 0x0.
        let minimized = size.width == 0
            || size.height == 0
            || (cfg!(windows)
                && self
                    .window
                    .as_ref()
                    .is_some_and(|window| window.is_minimized() == Some(true)));
        #[cfg(windows)]
        self.set_occluded(minimized || self.cloaking.cloaked());
        if minimized {
            return;
        }
        self.sync_toplevel_state();
        let Some(scale) = self.window.as_ref().map(|window| window.scale_factor()) else {
            return;
        };
        self.note_restored_size(size, scale);
        if self.is_redundant_configure(size, scale) {
            return;
        }
        self.apply_surface_geometry(size, scale);
    }

    pub(super) fn scale_factor_changed(&mut self, scale: f64) {
        self.sync_active_frame_rate();
        let Some(size) = self.window.as_ref().map(|window| window.surface_size()) else {
            return;
        };
        self.apply_surface_geometry(size, scale);
    }

    /// Wayland repeats the current configure after an interactive move;
    /// reconfiguring the swapchain or Chromium for it flashes the window.
    fn is_redundant_configure(&self, size: PhysicalSize<u32>, scale: f64) -> bool {
        size == self.surface_size && (scale - self.scale_factor).abs() < f64::EPSILON
    }

    fn apply_surface_geometry(&mut self, size: PhysicalSize<u32>, scale: f64) {
        self.cancel_popup_menu();
        self.surface_size = size;
        self.scale_factor = scale;
        #[cfg(not(target_os = "macos"))]
        self.lay_out_sheet();
        self.effect_regions_dirty = true;
        self.relayout_media();
        self.sync_accessibility_window();
        self.queue_resize_paint();
        if self.presented {
            self.render();
        } else if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    pub(super) fn focus_changed(&mut self, focused: bool) {
        self.sync_active_frame_rate();
        let focused = focused && self.config.visible;
        self.focused = focused;
        #[cfg(not(windows))]
        self.accessibility_focus_changed(focused);
        if focused {
            #[cfg(target_os = "macos")]
            self.install_app_menu();
            self.refresh_appearance();
            self.emit_parent_line(FOCUSED_LINE);
        } else {
            self.cancel_popup_menu();
            self.lose_pointer_capture();
            #[cfg(target_os = "linux")]
            self.surfaces_lost_keyboard();
        }
        self.send_control(if focused { "focus\t1\n" } else { "focus\t0\n" });
        if !focused && self.config.hide_on_blur && self.config.visible {
            self.hide_window("blur");
        } else {
            self.schedule_lifecycle_sync(if focused { "focus" } else { "blur" });
        }
    }

    /// Windows reports a minimized window only through its zero-sized surface
    /// and a cloaked one only to an accessibility hook, so either counts as
    /// the window being out of sight there, as Wayland reports it. A window the pointer moves or clicks on is in sight, even
    /// when the compositor wrongly keeps it suspended, as Mutter can after a
    /// surface leaves the window.
    pub(super) fn set_occluded(&mut self, occluded: bool) {
        if self.occluded == occluded {
            return;
        }
        self.occluded = occluded;
        self.media.set_occluded(occluded);
        #[cfg(target_os = "linux")]
        self.native_surfaces.set_occluded(occluded);
        self.schedule_lifecycle_sync(if occluded { "occluded" } else { "visible" });
        if !occluded && let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    pub(in crate::osr::host) fn remember_size(&self) {
        if self.config.remember_size
            && let Some(app_id) = &self.config.app_id
        {
            let maximized = self
                .window
                .as_ref()
                .is_some_and(|window| window.is_maximized());
            crate::window::remembered_size::save(
                app_id,
                self.config.width,
                self.config.height,
                maximized,
            );
        }
    }

    /// Keeps the size the window has while it isn't maximized or full screen,
    /// which is the size it reopens at when it remembers its size.
    fn note_restored_size(&mut self, size: PhysicalSize<u32>, scale: f64) {
        let Some(window) = &self.window else {
            return;
        };
        if window.is_maximized() || window.is_fullscreen() {
            return;
        }
        let logical = size.to_logical::<f64>(scale);
        self.config.width = logical.width.round() as u32;
        self.config.height = logical.height.round() as u32;
    }
}
