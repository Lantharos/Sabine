// ☢️ WARNING: RADIOACTIVE WINDOWS SLOP BELOW ☢️
//
// Normal page frames present straight into the browser host's own
// DirectComposition swapchain visual sitting above `page`. When an overlay,
// tooltip, popup, sheet, or splash needs `wgpu` composition, the window asks
// the browser for a shared-texture frame, draws `page` once with it, and clears
// the direct visual in the commit that follows so the transition never
// flickers. Native media visuals sit beneath `page`, which draws any rounded
// cutout through `opaque_rects` while `direct` keeps presenting the page
// directly above it.

use std::sync::Arc;

use windows::core::IUnknown;
use winit::window::Window;

use crate::osr::accel::SharedHandle;
use crate::osr::host::native::OsrNativeHost;
use crate::osr::host::types::{SurfaceGeometry, uses_sabine_chrome};
use crate::render::{Composition, ImageId};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum DirectMode {
    /// Browser sends shared-texture frames and `wgpu` draws `ImageId::Main`.
    #[default]
    Window,
    /// Window asked the browser to present directly and waits for `MainDirect`.
    Entering,
    /// `composition.direct` shows the browser's DirectComposition swapchain;
    /// `wgpu` omits `ImageId::Main` and stays idle during steady scrolling.
    Direct,
    /// Window asked the browser for a shared-texture frame; `composition.direct`
    /// stays visible until `wgpu` draws that frame, then detaches.
    Leaving,
}

/// Per-window DirectComposition direct presentation state on Windows.
#[derive(Default)]
pub(in crate::osr::host) struct WindowsDirect {
    composition: Option<Arc<Composition>>,
    surface: Option<IUnknown>,
    mode: DirectMode,
    handover_ready: bool,
    visual_bound: bool,
    visual_clip: Option<(u32, u32)>,
    failed: bool,
}

impl WindowsDirect {
    pub(in crate::osr::host) fn shows_page(&self) -> bool {
        self.mode == DirectMode::Direct
    }
}

impl OsrNativeHost {
    pub(in crate::osr::host) fn attach_windows_direct(&mut self, window: &dyn Window) {
        self.direct_windows.composition = Composition::for_window(window).ok();
        self.direct_windows.surface = None;
        self.direct_windows.mode = DirectMode::Window;
        self.direct_windows.handover_ready = false;
        self.direct_windows.visual_bound = false;
        self.direct_windows.visual_clip = None;
    }

    pub(in crate::osr::host) fn detach_windows_direct(&mut self) {
        if self.direct_windows.mode != DirectMode::Window {
            self.send_control("direct_present\t0\n");
        }
        if self.direct_windows.visual_bound
            && let Some(composition) = &self.direct_windows.composition
        {
            let _ = composition.hide_direct();
            composition.commit();
        }
        self.direct_windows.composition = None;
        self.direct_windows.surface = None;
        self.direct_windows.mode = DirectMode::Window;
        self.direct_windows.handover_ready = false;
        self.direct_windows.visual_bound = false;
        self.direct_windows.visual_clip = None;
    }

    pub(in crate::osr::host) fn reset_windows_direct(&mut self) {
        if self.direct_windows.mode != DirectMode::Window {
            self.send_control("direct_present\t0\n");
        }
        if self.direct_windows.visual_bound
            && let Some(composition) = &self.direct_windows.composition
        {
            let _ = composition.hide_direct();
            composition.commit();
        }
        self.direct_windows.surface = None;
        self.direct_windows.mode = DirectMode::Window;
        self.direct_windows.handover_ready = false;
        self.direct_windows.visual_bound = false;
        self.direct_windows.visual_clip = None;
    }

    fn windows_direct_eligible(&self) -> bool {
        !self.direct_windows.failed
            && self.direct_windows.composition.is_some()
            && self.config.visible
            && !uses_sabine_chrome(self.config.chrome)
            && !self.software_paint
            && self
                .renderer
                .as_ref()
                .is_some_and(|renderer| !renderer.uses_software_adapter())
    }

    fn windows_page_stays_direct(&self) -> bool {
        self.windows_direct_eligible()
            && self.overlays.is_empty()
            && self.tooltip.as_ref().is_none_or(|tooltip| !tooltip.shown)
            && self.popup_menu.is_none()
            && self.permission_prompt.is_none()
            && !self.sheets.is_open()
            && self.loading.is_none_or(|loading| !loading.splash_shown())
            && self.loading_fade.is_none()
            && !self.holds_last_frame()
    }

    /// Asks the browser to start direct presentation once the browser and
    /// renderer are ready and nothing overlays the page.
    pub(in crate::osr::host) fn sync_windows_direct(&mut self) {
        if self.direct_windows.mode == DirectMode::Window
            && self.browser_attached()
            && self.windows_page_stays_direct()
        {
            self.request_enter_windows_direct();
        }
    }

    fn request_enter_windows_direct(&mut self) {
        self.direct_windows.mode = DirectMode::Entering;
        self.direct_windows.handover_ready = false;
        if self.direct_windows.surface.is_none() {
            self.send_control("direct_present\t1\trebind\n");
        } else {
            self.send_control("direct_present\t1\n");
        }
    }

    pub(in crate::osr::host) fn direct_presentation_unavailable(&mut self) {
        self.fail_windows_direct("the browser could not create a DirectComposition swapchain");
    }

    fn fail_windows_direct(&mut self, reason: impl Into<String>) {
        if !std::mem::replace(&mut self.direct_windows.failed, true) {
            sabine_runtime::report_error(
                "render",
                format!(
                    "the page's frames go through the window's graphics device: {}",
                    reason.into()
                ),
            );
        }
        self.reset_windows_direct();
    }

    /// Notes that `wgpu` imported a fresh main frame while leaving direct mode.
    pub(in crate::osr::host) fn note_main_frame_drawable(&mut self) {
        if self.direct_windows.mode == DirectMode::Leaving {
            self.direct_windows.handover_ready = true;
        }
    }

    /// Handles a `MainDirect` notification from the browser host.
    /// Returns whether `wgpu` needs to draw a frame (backdrop/clear + commit).
    pub(in crate::osr::host) fn update_main_direct(
        &mut self,
        width: u32,
        height: u32,
        surface: Option<SharedHandle>,
    ) -> bool {
        if self.direct_windows.failed {
            return false;
        }
        // Always import an announced handle before any size-rejection return,
        // because the browser host records the surface id as announced once sent.
        if let Some(handle) = surface {
            let Some(composition) = self.direct_windows.composition.as_ref() else {
                return false;
            };
            match composition.import_surface(handle.raw()) {
                Ok(imported) => {
                    self.direct_windows.surface = Some(imported);
                    self.direct_windows.visual_bound = false;
                    self.direct_windows.visual_clip = None;
                }
                Err(error) => {
                    self.fail_windows_direct(format!(
                        "could not import direct composition surface: {error}"
                    ));
                    return true;
                }
            }
        }
        let geometry = SurfaceGeometry {
            x: 0,
            y: 0,
            width,
            height,
        };
        if !self.fits_page(geometry) {
            self.note_rejected_main_frame(geometry.size());
            self.retry_resize_paint();
            return false;
        }
        if self.direct_windows.surface.is_none() {
            if self.windows_page_stays_direct() && self.browser_attached() {
                self.request_enter_windows_direct();
            }
            return false;
        }

        self.main_surface = Some(geometry);
        if self.page_ready() {
            self.finish_loading();
        }
        self.clear_pending_resize_paint();

        if !self.windows_page_stays_direct() {
            if self.direct_windows.mode == DirectMode::Entering {
                self.direct_windows.mode = DirectMode::Window;
                self.send_control("direct_present\t0\n");
                return true;
            }
            return self.direct_windows.mode == DirectMode::Direct;
        }

        let already_direct =
            self.direct_windows.mode == DirectMode::Direct && self.direct_windows.visual_bound;
        self.direct_windows.mode = DirectMode::Direct;
        self.direct_windows.handover_ready = false;

        if !already_direct {
            if let Some(renderer) = &mut self.renderer {
                renderer.remove_image(&ImageId::Main);
            }
            return true;
        }

        self.apply_windows_direct_visual();
        self.note_main_frame_presented();
        false
    }

    /// Coordinates handover between direct presentation and `wgpu` before a
    /// window render pass. Returns whether `wgpu` should draw now.
    pub(in crate::osr::host) fn hand_over_windows_direct(&mut self) -> bool {
        let stays = self.windows_page_stays_direct();
        match self.direct_windows.mode {
            DirectMode::Window => {
                if stays && self.browser_attached() {
                    self.request_enter_windows_direct();
                }
                true
            }
            DirectMode::Entering => {
                if !stays {
                    self.direct_windows.mode = DirectMode::Window;
                    self.send_control("direct_present\t0\n");
                }
                true
            }
            DirectMode::Direct => {
                if stays {
                    return true;
                }
                if !self.browser_attached()
                    || self.loading.is_some_and(|loading| loading.splash_shown())
                    || self.main_surface.is_none()
                {
                    self.direct_windows.mode = DirectMode::Window;
                    self.direct_windows.handover_ready = false;
                    self.send_control("direct_present\t0\n");
                    return true;
                }
                self.direct_windows.mode = DirectMode::Leaving;
                self.direct_windows.handover_ready = false;
                self.send_control("direct_present\t0\n");
                false
            }
            DirectMode::Leaving => {
                if stays {
                    self.direct_windows.mode = DirectMode::Direct;
                    self.direct_windows.handover_ready = false;
                    if self.direct_windows.surface.is_none() {
                        self.send_control("direct_present\t1\trebind\n");
                    } else {
                        self.send_control("direct_present\t1\n");
                    }
                    return true;
                }
                if std::mem::take(&mut self.direct_windows.handover_ready)
                    || !self.browser_attached()
                    || self.loading.is_some_and(|loading| loading.splash_shown())
                {
                    self.direct_windows.mode = DirectMode::Window;
                    return true;
                }
                false
            }
        }
    }

    /// Synchronizes the DirectComposition `direct` visual with `DirectMode`
    /// right after `wgpu` presents `page`.
    pub(in crate::osr::host) fn apply_windows_direct_visual(&mut self) {
        let Some(composition) = self.direct_windows.composition.clone() else {
            return;
        };
        let should_show = matches!(
            self.direct_windows.mode,
            DirectMode::Direct | DirectMode::Leaving
        ) && self.main_surface_ready()
            && self.direct_windows.surface.is_some();
        if should_show {
            let clip = self.direct_clip_size();
            if !self.direct_windows.visual_bound {
                let Some(surface) = self.direct_windows.surface.as_ref() else {
                    return;
                };
                if let Err(error) = composition.show_direct(surface, clip.0, clip.1) {
                    self.fail_windows_direct(format!("could not bind direct visual: {error}"));
                    return;
                }
                self.direct_windows.visual_bound = true;
                self.direct_windows.visual_clip = Some(clip);
                composition.commit();
            } else if self.direct_windows.visual_clip != Some(clip) {
                if let Err(error) = composition.clip_direct(clip.0, clip.1) {
                    self.fail_windows_direct(format!("could not clip direct visual: {error}"));
                    return;
                }
                self.direct_windows.visual_clip = Some(clip);
                composition.commit();
            }
        } else if self.direct_windows.visual_bound {
            let _ = composition.hide_direct();
            self.direct_windows.visual_bound = false;
            self.direct_windows.visual_clip = None;
            composition.commit();
        }
    }

    fn direct_clip_size(&self) -> (u32, u32) {
        let (frame_w, frame_h) = self.main_surface.map_or(
            (self.surface_size.width, self.surface_size.height),
            SurfaceGeometry::size,
        );
        (
            frame_w.min(self.surface_size.width),
            frame_h.min(self.surface_size.height),
        )
    }
}
