// ☢️ WARNING: RADIOACTIVE WINDOWS SLOP BELOW ☢️
//
// Every browser surface (main page, popups, and guests) presents straight into
// its own DirectComposition flip-model swapchain visual — or into a D3D11
// IDCompositionSurface when software painting is active. Backdrop (solid color,
// opaque regions, rounded media cutouts, Sabine titlebar) sits beneath `main`,
// and native UI (splash, tooltips, sheets, permission prompts, popup menus)
// sits above `overlays`, both rasterized on the CPU and uploaded only when
// their DisplayList changes.

use std::collections::HashMap;
use std::sync::Arc;

use windows::Win32::Graphics::DirectComposition::{
    IDCompositionRectangleClip, IDCompositionVisual,
};
use windows::core::IUnknown;
use winit::window::Window;

use crate::osr::accel::SharedHandle;
use crate::osr::host::native::OsrNativeHost;
use crate::osr::host::types::SurfaceGeometry;
use crate::osr::protocol::OsrSurface;
use crate::render::{
    BgraImage, Composition, DcompBitmapSurface, DisplayList, ImageId, cpu::CpuRasterizer,
};

#[derive(PartialEq)]
struct ChromeSignature {
    list: DisplayList,
    size: (u32, u32),
    scale_bits: u32,
}

impl ChromeSignature {
    fn new(list: DisplayList, size: (u32, u32), scale: f32) -> Self {
        Self {
            list,
            size,
            scale_bits: scale.to_bits(),
        }
    }
}

struct OverlayVisual {
    visual: IDCompositionVisual,
    clip: IDCompositionRectangleClip,
    direct: Option<IUnknown>,
    software: DcompBitmapSurface,
    bound_direct: bool,
    offset: (f32, f32),
    clip_size: (u32, u32),
}

impl OverlayVisual {
    fn new(composition: &Composition) -> windows::core::Result<Self> {
        unsafe {
            let device = composition.device();
            let visual = device.CreateVisual()?;
            let clip = device.CreateRectangleClip()?;
            visual.SetClip(&clip)?;
            Ok(Self {
                visual,
                clip,
                direct: None,
                software: DcompBitmapSurface::default(),
                bound_direct: false,
                offset: (f32::NAN, f32::NAN),
                clip_size: (0, 0),
            })
        }
    }

    fn place(&mut self, offset: (f32, f32), size: (u32, u32)) -> windows::core::Result<bool> {
        let mut changed = false;
        if self.offset != offset {
            unsafe {
                self.visual.SetOffsetX2(offset.0)?;
                self.visual.SetOffsetY2(offset.1)?;
            }
            self.offset = offset;
            changed = true;
        }
        if self.clip_size != size {
            unsafe {
                self.clip.SetLeft2(0.0)?;
                self.clip.SetTop2(0.0)?;
                self.clip.SetRight2(size.0 as f32)?;
                self.clip.SetBottom2(size.1 as f32)?;
            }
            self.clip_size = size;
            changed = true;
        }
        Ok(changed)
    }
}

/// Native DirectComposition multi-layer compositor for a single Windows window.
pub(in crate::osr::host) struct WindowsCompositor {
    composition: Arc<Composition>,
    rasterizer: CpuRasterizer,
    empty_images: HashMap<ImageId, BgraImage>,
    backdrop_surface: DcompBitmapSurface,
    ui_surface: DcompBitmapSurface,
    last_backdrop: Option<ChromeSignature>,
    last_ui: Option<ChromeSignature>,
    main_direct: Option<IUnknown>,
    main_direct_bound: bool,
    main_software: DcompBitmapSurface,
    main_placement: Option<(u32, u32, u32)>,
    overlays: HashMap<Arc<str>, OverlayVisual>,
}

impl WindowsCompositor {
    pub(in crate::osr::host) fn new(window: &dyn Window) -> Result<Self, String> {
        let composition = Composition::for_window(window)?;
        Ok(Self {
            composition,
            rasterizer: CpuRasterizer::new(),
            empty_images: HashMap::new(),
            backdrop_surface: DcompBitmapSurface::default(),
            ui_surface: DcompBitmapSurface::default(),
            last_backdrop: None,
            last_ui: None,
            main_direct: None,
            main_direct_bound: false,
            main_software: DcompBitmapSurface::default(),
            main_placement: None,
            overlays: HashMap::new(),
        })
    }

    pub(in crate::osr::host) fn adapter_luid(&self) -> &str {
        self.composition.adapter_luid()
    }

    pub(in crate::osr::host) fn uses_software_adapter(&self) -> bool {
        self.composition.uses_software_adapter()
    }

    fn clear_layers(&mut self) {
        self.main_direct = None;
        if self.main_direct_bound {
            let _ = unsafe { self.composition.main_visual().SetContent(None) };
            self.main_direct_bound = false;
        }
        self.main_software.clear(self.composition.main_visual());
        self.main_placement = None;
        for (_, overlay) in self.overlays.drain() {
            let _ = unsafe { self.composition.overlays().RemoveVisual(&overlay.visual) };
        }
        self.ui_surface.clear(self.composition.ui());
        self.last_ui = None;
        self.composition.commit();
    }

    fn hide_overlay(&mut self, id: &str) {
        if let Some(overlay) = self.overlays.remove(id) {
            let _ = unsafe { self.composition.overlays().RemoveVisual(&overlay.visual) };
            self.composition.commit();
        }
    }

    fn clear_overlays(&mut self) {
        if self.overlays.is_empty() {
            return;
        }
        for (_, overlay) in self.overlays.drain() {
            let _ = unsafe { self.composition.overlays().RemoveVisual(&overlay.visual) };
        }
        self.composition.commit();
    }

    fn restack_overlays(&mut self, order: &[Arc<str>]) {
        if self.overlays.is_empty() {
            return;
        }
        let container = self.composition.overlays();
        let _ = unsafe { container.RemoveAllVisuals() };
        let mut previous: Option<&IDCompositionVisual> = None;
        for id in order {
            if let Some(overlay) = self.overlays.get(id) {
                let _ = unsafe { container.AddVisual(&overlay.visual, true, previous) };
                previous = Some(&overlay.visual);
            }
        }
        self.composition.commit();
    }
}

impl Drop for WindowsCompositor {
    fn drop(&mut self) {
        self.backdrop_surface.clear(self.composition.backdrop());
        self.clear_layers();
    }
}

impl OsrNativeHost {
    pub(in crate::osr::host) fn start_windows_compositor(&mut self) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        let compositor = match WindowsCompositor::new(window.as_ref()) {
            Ok(compositor) => compositor,
            Err(error) => {
                self.fail(format!(
                    "Could not initialize DirectComposition rendering: {error}"
                ));
                self.mark_closed();
                return;
            }
        };
        let adapter = compositor.adapter_luid().to_string();
        self.windows = Some(compositor);
        if self.browser_adapter.as_ref() != Some(&adapter) && self.browser_attached() {
            sabine_runtime::report_error(
                "gpu",
                "The browser paints on another graphics adapter; restarting it on the window's",
            );
            self.relaunch_browser();
        }
        self.launch_child();
        if self.browser_attached() {
            self.send_control("direct_rebind\n");
        }
        if self.config.visible
            && let Some(window) = &self.window
        {
            window.request_redraw();
        }
    }

    pub(in crate::osr::host) fn detach_windows_compositor(&mut self) {
        self.windows = None;
    }

    pub(in crate::osr::host) fn clear_windows_layers(&mut self) {
        self.software_surfaces.clear();
        if let Some(windows) = &mut self.windows {
            windows.clear_layers();
        }
    }

    pub(in crate::osr::host) fn hide_windows_overlay(&mut self, id: &str) {
        if let Some(windows) = &mut self.windows {
            windows.hide_overlay(id);
        }
    }

    pub(in crate::osr::host) fn clear_windows_overlays(&mut self) {
        if let Some(windows) = &mut self.windows {
            windows.clear_overlays();
        }
    }

    pub(in crate::osr::host) fn sync_windows_overlay_order(&mut self) {
        if self.windows.is_none() {
            return;
        }
        let order: Vec<Arc<str>> = self
            .overlays
            .in_drawing_order()
            .map(|(id, _)| Arc::clone(id))
            .collect();
        if let Some(windows) = &mut self.windows {
            windows.restack_overlays(&order);
        }
    }

    /// Handles a DirectComposition swapchain announcement or update from the
    /// browser host for Main, Popup, or Guest surfaces.
    pub(in crate::osr::host) fn update_windows_direct_surface(
        &mut self,
        surface: OsrSurface,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        handle: Option<SharedHandle>,
    ) -> bool {
        let image = self.image_id(&surface);
        // Always import an announced handle before any size-rejection return,
        // because the browser host records the surface id as announced once sent.
        if let Some(handle) = handle {
            let Some(windows) = self.windows.as_mut() else {
                return false;
            };
            let imported = match windows.composition.import_surface(handle.raw()) {
                Ok(imported) => imported,
                Err(error) => {
                    self.paint_in_software(&format!(
                        "could not import DirectComposition surface: {error}"
                    ));
                    return false;
                }
            };
            match &image {
                ImageId::Main => {
                    windows.main_direct = Some(imported);
                    windows.main_direct_bound = false;
                    windows
                        .main_software
                        .clear(windows.composition.main_visual());
                }
                ImageId::Overlay(id) => {
                    let created = !windows.overlays.contains_key(id);
                    if created {
                        match OverlayVisual::new(&windows.composition) {
                            Ok(layer) => {
                                windows.overlays.insert(Arc::clone(id), layer);
                            }
                            Err(error) => {
                                sabine_runtime::report_error(
                                    "render",
                                    format!("could not create overlay visual: {error}"),
                                );
                                return false;
                            }
                        }
                    }
                    if let Some(layer) = windows.overlays.get_mut(id) {
                        layer.direct = Some(imported);
                        layer.bound_direct = false;
                        layer.software.clear(&layer.visual);
                    }
                    if created {
                        self.overlays.place_direct(
                            id,
                            SurfaceGeometry {
                                x,
                                y,
                                width,
                                height,
                            },
                        );
                        self.sync_windows_overlay_order();
                    }
                }
            }
        }

        let geometry = SurfaceGeometry {
            x,
            y,
            width,
            height,
        };
        if surface == OsrSurface::Main && !self.fits_page(geometry) {
            self.note_rejected_main_frame(geometry.size());
            self.retry_resize_paint();
            return false;
        }

        let scale = self.scale();
        let top = self.titlebar_height();
        let top_px = (f64::from(top) * scale).round().max(0.0) as u32;

        match &image {
            ImageId::Main => {
                let clip_w = width.min(self.surface_size.width);
                let clip_h = height.min(self.surface_size.height.saturating_sub(top_px));
                let Some(windows) = self.windows.as_mut() else {
                    return false;
                };
                if windows.main_direct.is_none() {
                    if self.browser_attached() {
                        self.send_control("direct_rebind\n");
                    }
                    return false;
                }
                let mut needs_commit = false;
                if !windows.main_direct_bound
                    && let Some(direct) = windows.main_direct.as_ref()
                {
                    if let Err(error) =
                        unsafe { windows.composition.main_visual().SetContent(direct) }
                    {
                        sabine_runtime::report_error(
                            "render",
                            format!("could not bind main visual: {error}"),
                        );
                        return false;
                    }
                    windows.main_direct_bound = true;
                    needs_commit = true;
                }
                let placement = (top_px, clip_w, clip_h);
                if windows.main_placement != Some(placement) {
                    if let Err(error) =
                        windows
                            .composition
                            .place_main(top_px as f32, clip_w, clip_h)
                    {
                        sabine_runtime::report_error(
                            "render",
                            format!("could not place main visual: {error}"),
                        );
                        return false;
                    }
                    windows.main_placement = Some(placement);
                    needs_commit = true;
                }
                if needs_commit {
                    windows.composition.commit();
                }
                self.main_surface = Some(geometry);
                if self.page_ready() {
                    self.finish_loading();
                }
                self.clear_pending_resize_paint();
                self.note_main_frame_presented();
                self.note_window_frame();
                false
            }
            ImageId::Overlay(id) => {
                let offset = (
                    (f64::from(x) * scale).round() as f32,
                    ((f64::from(top) + f64::from(y)) * scale).round() as f32,
                );
                let inserted = self.overlays.place_direct(id, geometry);
                let mut restack = inserted;
                let Some(windows) = self.windows.as_mut() else {
                    return false;
                };
                if !windows.overlays.contains_key(id) {
                    if self.browser_attached() {
                        self.send_control("direct_rebind\n");
                    }
                    return false;
                }
                let mut needs_commit = false;
                if let Some(layer) = windows.overlays.get_mut(id) {
                    if !layer.bound_direct
                        && let Some(direct) = layer.direct.as_ref()
                    {
                        if let Err(error) = unsafe { layer.visual.SetContent(direct) } {
                            sabine_runtime::report_error(
                                "render",
                                format!("could not bind overlay visual: {error}"),
                            );
                            return false;
                        }
                        layer.bound_direct = true;
                        needs_commit = true;
                        restack = true;
                    }
                    if let Ok(moved) = layer.place(offset, (width, height)) {
                        needs_commit |= moved;
                    }
                }
                if restack {
                    self.sync_windows_overlay_order();
                } else if needs_commit && let Some(windows) = self.windows.as_ref() {
                    windows.composition.commit();
                }
                false
            }
        }
    }

    /// Uploads a software `PaintBatch` surface into `main` or an overlay
    /// `IDCompositionVisual` when accelerated direct presentation is inactive.
    pub(in crate::osr::host) fn present_windows_software(
        &mut self,
        image: &ImageId,
        geometry: SurfaceGeometry,
        pixels: &BgraImage,
    ) -> bool {
        let scale = self.scale();
        let top = self.titlebar_height();
        let top_px = (f64::from(top) * scale).round().max(0.0) as u32;
        match image {
            ImageId::Main => {
                let clip_w = geometry.width.min(self.surface_size.width);
                let clip_h = geometry
                    .height
                    .min(self.surface_size.height.saturating_sub(top_px));
                let Some(windows) = self.windows.as_mut() else {
                    return false;
                };
                windows.main_direct = None;
                windows.main_direct_bound = false;
                if let Err(error) = windows.main_software.upload(
                    &windows.composition,
                    windows.composition.main_visual(),
                    pixels.width,
                    pixels.height,
                    self.config.transparent,
                    &pixels.bytes,
                ) {
                    sabine_runtime::report_error(
                        "render",
                        format!("could not upload software page frame: {error}"),
                    );
                    return false;
                }
                let placement = (top_px, clip_w, clip_h);
                if windows.main_placement != Some(placement) {
                    let _ = windows
                        .composition
                        .place_main(top_px as f32, clip_w, clip_h);
                    windows.main_placement = Some(placement);
                }
                windows.composition.commit();
                self.note_window_frame();
                true
            }
            ImageId::Overlay(id) => {
                let offset = (
                    (f64::from(geometry.x) * scale).round() as f32,
                    ((f64::from(top) + f64::from(geometry.y)) * scale).round() as f32,
                );
                let inserted = self.overlays.place_direct(id, geometry);
                let Some(windows) = self.windows.as_mut() else {
                    return false;
                };
                let created = !windows.overlays.contains_key(id);
                if created {
                    match OverlayVisual::new(&windows.composition) {
                        Ok(layer) => {
                            windows.overlays.insert(Arc::clone(id), layer);
                        }
                        Err(error) => {
                            sabine_runtime::report_error(
                                "render",
                                format!("could not create overlay visual: {error}"),
                            );
                            return false;
                        }
                    }
                }
                let Some(layer) = windows.overlays.get_mut(id) else {
                    return false;
                };
                layer.direct = None;
                layer.bound_direct = false;
                if let Err(error) = layer.software.upload(
                    &windows.composition,
                    &layer.visual,
                    pixels.width,
                    pixels.height,
                    true,
                    &pixels.bytes,
                ) {
                    sabine_runtime::report_error(
                        "render",
                        format!("could not upload software overlay frame: {error}"),
                    );
                    return false;
                }
                let _ = layer.place(offset, (geometry.width, geometry.height));
                if created || inserted {
                    self.sync_windows_overlay_order();
                } else {
                    windows.composition.commit();
                }
                true
            }
        }
    }

    /// Rasterizes changed `backdrop` and `ui` display lists into DirectComposition.
    pub(in crate::osr::host) fn render_windows_chrome(
        &mut self,
        backdrop: DisplayList,
        ui: DisplayList,
        size: (u32, u32),
        scale: f32,
    ) -> bool {
        if size.0 == 0 || size.1 == 0 {
            return false;
        }
        let transparent = self.config.transparent;
        let top_px = (f64::from(self.titlebar_height()) * f64::from(scale))
            .round()
            .max(0.0) as u32;
        let main_clip = self.main_surface.map(|surface| {
            (
                top_px,
                surface.width.min(size.0),
                surface.height.min(size.1.saturating_sub(top_px)),
            )
        });
        let Some(windows) = self.windows.as_mut() else {
            return false;
        };
        let mut needs_commit = false;

        // 1. Update backdrop visual beneath main.
        let backdrop_sig = ChromeSignature::new(backdrop, size, scale);
        if windows.last_backdrop.as_ref() != Some(&backdrop_sig) {
            if backdrop_sig.list.commands.is_empty() && backdrop_sig.list.background.a == 0.0 {
                needs_commit |= windows
                    .backdrop_surface
                    .clear(windows.composition.backdrop());
            } else {
                windows.rasterizer.render(
                    &backdrop_sig.list,
                    &windows.empty_images,
                    size.0,
                    size.1,
                    scale,
                );
                if let Err(error) = windows.backdrop_surface.upload(
                    &windows.composition,
                    windows.composition.backdrop(),
                    size.0,
                    size.1,
                    transparent,
                    windows.rasterizer.pixels(),
                ) {
                    sabine_runtime::report_error(
                        "render",
                        format!("could not upload window backdrop: {error}"),
                    );
                    return false;
                }
                needs_commit = true;
            }
            windows.last_backdrop = Some(backdrop_sig);
        }

        // 2. Keep main visual clip synchronized with window size during resize.
        if let Some(placement) = main_clip
            && windows.main_placement != Some(placement)
            && (windows.main_direct_bound || windows.main_direct.is_none())
            && windows
                .composition
                .place_main(placement.0 as f32, placement.1, placement.2)
                .is_ok()
        {
            windows.main_placement = Some(placement);
            needs_commit = true;
        }

        // 3. Update topmost UI overlay visual above page & overlays.
        if ui.commands.is_empty() {
            needs_commit |= windows.ui_surface.clear(windows.composition.ui());
            windows.last_ui = None;
        } else {
            let ui_sig = ChromeSignature::new(ui, size, scale);
            if windows.last_ui.as_ref() != Some(&ui_sig) {
                windows.rasterizer.render(
                    &ui_sig.list,
                    &windows.empty_images,
                    size.0,
                    size.1,
                    scale,
                );
                if let Err(error) = windows.ui_surface.upload(
                    &windows.composition,
                    windows.composition.ui(),
                    size.0,
                    size.1,
                    true,
                    windows.rasterizer.pixels(),
                ) {
                    sabine_runtime::report_error(
                        "render",
                        format!("could not upload UI overlay: {error}"),
                    );
                    return false;
                }
                windows.last_ui = Some(ui_sig);
                needs_commit = true;
            }
        }

        if needs_commit {
            windows.composition.commit();
        }
        true
    }
}
