use std::collections::HashMap;
use std::sync::Arc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSView;
use objc2_core_foundation::{CFData, CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo, kCGColorSpaceSRGB,
};
use objc2_io_surface::IOSurfaceRef;
use objc2_quartz_core::{CALayer, CATransaction};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use crate::osr::control::SlotRelease;
use crate::osr::host::native::OsrNativeHost;
use crate::osr::host::types::SurfaceGeometry;
use crate::osr::protocol::OsrAccelFrame;
use crate::render::{BgraImage, DisplayList, ImageId, cpu::CpuRasterizer};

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

struct ContentLayer {
    layer: Retained<CALayer>,
    current_release: Option<SlotRelease>,
    previous_release: Option<SlotRelease>,
}

impl ContentLayer {
    fn new() -> Self {
        let layer = CALayer::new();
        layer.setHidden(true);
        layer.setMasksToBounds(true);
        Self {
            layer,
            current_release: None,
            previous_release: None,
        }
    }

    fn hide(&mut self) {
        self.current_release = None;
        self.previous_release = None;
        self.layer.setHidden(true);
        unsafe { self.layer.setContents(None) };
    }
}

/// Native Core Animation multi-layer compositor for a single macOS window:
/// `media` (at index 0 on `root`) → `backdrop` → `main` → `overlays` → `ui`.
pub(in crate::osr::host) struct MacosCompositor {
    root: Retained<CALayer>,
    stage: Retained<CALayer>,
    backdrop: Retained<CALayer>,
    main: ContentLayer,
    overlays_container: Retained<CALayer>,
    overlays: HashMap<Arc<str>, ContentLayer>,
    ui: Retained<CALayer>,
    color_space: CFRetained<CGColorSpace>,
    rasterizer: CpuRasterizer,
    empty_images: HashMap<ImageId, BgraImage>,
    last_backdrop: Option<ChromeSignature>,
    last_ui: Option<ChromeSignature>,
}

impl MacosCompositor {
    pub(in crate::osr::host) fn new(window: &dyn Window) -> Result<Self, String> {
        let Ok(RawWindowHandle::AppKit(handle)) =
            window.window_handle().map(|handle| handle.as_raw())
        else {
            return Err("the window has no AppKit view".to_string());
        };
        let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
        view.setWantsLayer(true);
        let root = view.layer().ok_or("the window has no layer")?;
        let color_space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))
            .or_else(CGColorSpace::new_device_rgb)
            .ok_or("could not create sRGB color space")?;

        let stage = CALayer::new();
        let backdrop = CALayer::new();
        let main = ContentLayer::new();
        let overlays_container = CALayer::new();
        let ui = CALayer::new();

        transaction(|| {
            let bounds = root.bounds();
            stage.setFrame(bounds);
            backdrop.setFrame(bounds);
            backdrop.setHidden(true);
            overlays_container.setFrame(bounds);
            ui.setFrame(bounds);
            ui.setHidden(true);
            ui.setOpaque(false);

            stage.addSublayer(&backdrop);
            stage.addSublayer(&main.layer);
            stage.addSublayer(&overlays_container);
            stage.addSublayer(&ui);
            root.addSublayer(&stage);
        });

        Ok(Self {
            root,
            stage,
            backdrop,
            main,
            overlays_container,
            overlays: HashMap::new(),
            ui,
            color_space,
            rasterizer: CpuRasterizer::new(),
            empty_images: HashMap::new(),
            last_backdrop: None,
            last_ui: None,
        })
    }

    fn sync_stage_bounds(&self) -> (CGRect, bool) {
        let bounds = self.root.bounds();
        if self.stage.frame() != bounds {
            self.stage.setFrame(bounds);
            self.overlays_container.setFrame(bounds);
        }
        (bounds, self.stage.contentsAreFlipped())
    }

    fn clear_layers(&mut self) {
        transaction(|| {
            self.main.hide();
            for (_, mut overlay) in self.overlays.drain() {
                overlay.hide();
                overlay.layer.removeFromSuperlayer();
            }
            self.ui.setHidden(true);
            unsafe { self.ui.setContents(None) };
        });
        self.last_ui = None;
    }

    fn hide_overlay(&mut self, id: &str) {
        if let Some(mut overlay) = self.overlays.remove(id) {
            transaction(|| {
                overlay.hide();
                overlay.layer.removeFromSuperlayer();
            });
        }
    }

    fn clear_overlays(&mut self) {
        if self.overlays.is_empty() {
            return;
        }
        transaction(|| {
            for (_, mut overlay) in self.overlays.drain() {
                overlay.hide();
                overlay.layer.removeFromSuperlayer();
            }
        });
    }

    fn restack_overlays(&self, order: &[Arc<str>]) {
        if self.overlays.is_empty() {
            return;
        }
        transaction(|| {
            for id in order {
                if let Some(overlay) = self.overlays.get(id) {
                    overlay.layer.removeFromSuperlayer();
                    self.overlays_container.addSublayer(&overlay.layer);
                }
            }
        });
    }
}

impl Drop for MacosCompositor {
    fn drop(&mut self) {
        transaction(|| {
            self.main.hide();
            for (_, mut overlay) in self.overlays.drain() {
                overlay.hide();
                overlay.layer.removeFromSuperlayer();
            }
            unsafe {
                self.backdrop.setContents(None);
                self.ui.setContents(None);
            }
            self.stage.removeFromSuperlayer();
        });
    }
}

impl OsrNativeHost {
    pub(in crate::osr::host) fn start_macos_compositor(&mut self) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        match MacosCompositor::new(window.as_ref()) {
            Ok(compositor) => {
                self.macos = Some(compositor);
                self.send_control("repaint\n");
                if self.config.visible
                    && let Some(window) = &self.window
                {
                    window.request_redraw();
                }
            }
            Err(error) => {
                self.fail(format!(
                    "Could not initialize Core Animation rendering: {error}"
                ));
                self.mark_closed();
            }
        }
    }

    pub(in crate::osr::host) fn detach_macos_compositor(&mut self) {
        self.macos = None;
    }

    pub(in crate::osr::host) fn clear_macos_layers(&mut self) {
        self.software_surfaces.clear();
        if let Some(macos) = &mut self.macos {
            macos.clear_layers();
        }
    }

    pub(in crate::osr::host) fn hide_macos_overlay(&mut self, id: &str) {
        if let Some(macos) = &mut self.macos {
            macos.hide_overlay(id);
        }
    }

    pub(in crate::osr::host) fn clear_macos_overlays(&mut self) {
        if let Some(macos) = &mut self.macos {
            macos.clear_overlays();
        }
    }

    pub(in crate::osr::host) fn sync_macos_overlay_order(&self) {
        let Some(macos) = &self.macos else {
            return;
        };
        let order: Vec<Arc<str>> = self
            .overlays
            .in_drawing_order()
            .map(|(id, _)| Arc::clone(id))
            .collect();
        macos.restack_overlays(&order);
    }

    /// Presents an accelerated IOSurface directly on `main` or an overlay `CALayer`.
    pub(in crate::osr::host) fn present_macos_iosurface(
        &mut self,
        frame: &OsrAccelFrame,
        image: &ImageId,
        release: SlotRelease,
    ) -> bool {
        let Some(surface) = frame.resource.as_ref() else {
            return false;
        };
        let surface_w = surface.width() as f64;
        let surface_h = surface.height() as f64;
        if surface_w <= 0.0 || surface_h <= 0.0 {
            return false;
        }
        let scale = self.scale();
        let top = f64::from(self.titlebar_height());
        let transparent = match image {
            ImageId::Main => self.config.transparent,
            ImageId::Overlay(_) => true,
        };
        let (x, y, width, height) = match image {
            ImageId::Main => {
                let page_w = f64::from(self.logical_width()).max(1.0);
                let page_h = (f64::from(self.logical_height()) - top).max(1.0);
                (
                    0.0,
                    top,
                    (f64::from(frame.visible_width) / scale).min(page_w),
                    (f64::from(frame.visible_height) / scale).min(page_h),
                )
            }
            ImageId::Overlay(_) => (
                f64::from(frame.x),
                top + f64::from(frame.y),
                (f64::from(frame.visible_width) / scale).max(1.0),
                (f64::from(frame.visible_height) / scale).max(1.0),
            ),
        };

        let Some(macos) = self.macos.as_mut() else {
            return false;
        };
        let mut created_overlay = false;
        transaction(|| {
            let (bounds, root_flipped) = macos.sync_stage_bounds();
            let layer = match image {
                ImageId::Main => &mut macos.main,
                ImageId::Overlay(id) => {
                    if !macos.overlays.contains_key(id) {
                        let content = ContentLayer::new();
                        macos.overlays_container.addSublayer(&content.layer);
                        macos.overlays.insert(Arc::clone(id), content);
                        created_overlay = true;
                    }
                    macos.overlays.get_mut(id).expect("overlay layer exists")
                }
            };
            let flipped = layer.layer.contentsAreFlipped();
            let contents_rect = iosurface_contents_rect(
                flipped,
                surface_w,
                surface_h,
                f64::from(frame.visible_x),
                f64::from(frame.visible_y),
                f64::from(frame.visible_width),
                f64::from(frame.visible_height),
            );
            let rect = layer_frame(root_flipped, bounds.size.height, x, y, width, height);
            layer.layer.setOpaque(!transparent);
            layer.layer.setContentsScale(scale);
            layer.layer.setContentsRect(contents_rect);
            layer.layer.setFrame(rect);
            let surface_obj =
                unsafe { &*((&**surface as *const IOSurfaceRef).cast::<AnyObject>()) };
            unsafe { layer.layer.setContents(Some(surface_obj)) };
            layer.layer.setHidden(false);
            layer.previous_release = layer.current_release.replace(release);
        });
        if created_overlay {
            self.sync_macos_overlay_order();
        }
        if matches!(image, ImageId::Main) {
            self.note_window_frame();
        }
        true
    }

    /// Uploads a software `PaintBatch` surface via `CGImage` onto `main` or an overlay `CALayer`.
    pub(in crate::osr::host) fn present_macos_software(
        &mut self,
        image: &ImageId,
        geometry: SurfaceGeometry,
        pixels: &BgraImage,
    ) -> bool {
        let scale = self.scale();
        let top = f64::from(self.titlebar_height());
        let transparent = match image {
            ImageId::Main => self.config.transparent,
            ImageId::Overlay(_) => true,
        };
        let (x, y, width, height) = match image {
            ImageId::Main => {
                let page_w = f64::from(self.logical_width()).max(1.0);
                let page_h = (f64::from(self.logical_height()) - top).max(1.0);
                (
                    0.0,
                    top,
                    (f64::from(geometry.width) / scale).min(page_w),
                    (f64::from(geometry.height) / scale).min(page_h),
                )
            }
            ImageId::Overlay(_) => (
                f64::from(geometry.x),
                top + f64::from(geometry.y),
                (f64::from(geometry.width) / scale).max(1.0),
                (f64::from(geometry.height) / scale).max(1.0),
            ),
        };

        let Some(macos) = self.macos.as_mut() else {
            return false;
        };
        let Some(cg_image) = bgra_to_cg_image(
            &macos.color_space,
            pixels.width,
            pixels.height,
            transparent,
            &pixels.bytes,
        ) else {
            return false;
        };
        let mut created_overlay = false;
        transaction(|| {
            let (bounds, root_flipped) = macos.sync_stage_bounds();
            let layer = match image {
                ImageId::Main => &mut macos.main,
                ImageId::Overlay(id) => {
                    if !macos.overlays.contains_key(id) {
                        let content = ContentLayer::new();
                        macos.overlays_container.addSublayer(&content.layer);
                        macos.overlays.insert(Arc::clone(id), content);
                        created_overlay = true;
                    }
                    macos.overlays.get_mut(id).expect("overlay layer exists")
                }
            };
            let rect = layer_frame(root_flipped, bounds.size.height, x, y, width, height);
            layer.layer.setOpaque(!transparent);
            layer.layer.setContentsScale(scale);
            layer.layer.setContentsRect(UNIT_RECT);
            layer.layer.setFrame(rect);
            let image_obj = unsafe { &*((&*cg_image as *const CGImage).cast::<AnyObject>()) };
            unsafe { layer.layer.setContents(Some(image_obj)) };
            layer.layer.setHidden(false);
            layer.current_release = None;
            layer.previous_release = None;
        });
        if created_overlay {
            self.sync_macos_overlay_order();
        }
        if matches!(image, ImageId::Main) {
            self.note_window_frame();
        }
        true
    }

    /// Rasterizes changed `backdrop` and `ui` display lists into Core Animation layers.
    pub(in crate::osr::host) fn render_macos_chrome(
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
        let Some(macos) = self.macos.as_mut() else {
            return false;
        };
        let backdrop_sig = ChromeSignature::new(backdrop, size, scale);
        let backdrop_dirty = macos.last_backdrop.as_ref() != Some(&backdrop_sig);
        let ui_empty = ui.commands.is_empty();
        let ui_sig = (!ui_empty).then(|| ChromeSignature::new(ui, size, scale));
        let ui_dirty = ui_sig.as_ref() != macos.last_ui.as_ref();

        let backdrop_image = if backdrop_dirty
            && !(backdrop_sig.list.commands.is_empty() && backdrop_sig.list.background.a == 0.0)
        {
            macos.rasterizer.render(
                &backdrop_sig.list,
                &macos.empty_images,
                size.0,
                size.1,
                scale,
            );
            bgra_to_cg_image(
                &macos.color_space,
                size.0,
                size.1,
                transparent,
                macos.rasterizer.pixels(),
            )
        } else {
            None
        };

        let ui_image = if ui_dirty && let Some(sig) = ui_sig.as_ref() {
            macos
                .rasterizer
                .render(&sig.list, &macos.empty_images, size.0, size.1, scale);
            bgra_to_cg_image(
                &macos.color_space,
                size.0,
                size.1,
                true,
                macos.rasterizer.pixels(),
            )
        } else {
            None
        };

        transaction(|| {
            let (bounds, _) = macos.sync_stage_bounds();
            if backdrop_dirty {
                if let Some(image) = backdrop_image.as_ref() {
                    let obj = unsafe { &*((&**image as *const CGImage).cast::<AnyObject>()) };
                    macos.backdrop.setOpaque(!transparent);
                    macos.backdrop.setContentsScale(f64::from(scale));
                    macos.backdrop.setFrame(bounds);
                    unsafe { macos.backdrop.setContents(Some(obj)) };
                    macos.backdrop.setHidden(false);
                } else {
                    macos.backdrop.setHidden(true);
                    unsafe { macos.backdrop.setContents(None) };
                }
            } else if macos.backdrop.frame() != bounds {
                macos.backdrop.setFrame(bounds);
            }

            if ui_dirty {
                if let Some(image) = ui_image.as_ref() {
                    let obj = unsafe { &*((&**image as *const CGImage).cast::<AnyObject>()) };
                    macos.ui.setOpaque(false);
                    macos.ui.setContentsScale(f64::from(scale));
                    macos.ui.setFrame(bounds);
                    unsafe { macos.ui.setContents(Some(obj)) };
                    macos.ui.setHidden(false);
                } else {
                    macos.ui.setHidden(true);
                    unsafe { macos.ui.setContents(None) };
                }
            } else if !ui_empty && macos.ui.frame() != bounds {
                macos.ui.setFrame(bounds);
            }
        });

        if backdrop_dirty {
            macos.last_backdrop = Some(backdrop_sig);
        }
        if ui_dirty {
            macos.last_ui = ui_sig;
        }
        true
    }
}

const UNIT_RECT: CGRect = CGRect {
    origin: CGPoint { x: 0.0, y: 0.0 },
    size: CGSize {
        width: 1.0,
        height: 1.0,
    },
};

fn transaction(change: impl FnOnce()) {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    change();
    CATransaction::commit();
}

fn layer_frame(
    root_flipped: bool,
    root_height: f64,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> CGRect {
    let origin_y = if root_flipped {
        y
    } else {
        root_height - y - height
    };
    CGRect::new(CGPoint::new(x, origin_y), CGSize::new(width, height))
}

fn iosurface_contents_rect(
    layer_flipped: bool,
    surface_w: f64,
    surface_h: f64,
    visible_x: f64,
    visible_y: f64,
    visible_w: f64,
    visible_h: f64,
) -> CGRect {
    let rx = (visible_x / surface_w).clamp(0.0, 1.0);
    let rw = (visible_w / surface_w).clamp(0.0, 1.0 - rx);
    let rh = (visible_h / surface_h).clamp(0.0, 1.0);
    let ry = if layer_flipped {
        (visible_y / surface_h).clamp(0.0, 1.0 - rh)
    } else {
        ((surface_h - visible_y - visible_h) / surface_h).clamp(0.0, 1.0 - rh)
    };
    CGRect::new(CGPoint::new(rx, ry), CGSize::new(rw, rh))
}

fn bgra_to_cg_image(
    color_space: &CGColorSpace,
    width: u32,
    height: u32,
    transparent: bool,
    pixels: &[u8],
) -> Option<CFRetained<CGImage>> {
    if width == 0 || height == 0 {
        return None;
    }
    let bytes_per_row = (width as usize).checked_mul(4)?;
    let expected = bytes_per_row.checked_mul(height as usize)?;
    if pixels.len() != expected {
        return None;
    }
    let data = CFData::from_bytes(pixels);
    let provider = CGDataProvider::with_cf_data(Some(&data))?;
    let alpha = if transparent {
        CGImageAlphaInfo::PremultipliedFirst.0
    } else {
        CGImageAlphaInfo::NoneSkipFirst.0
    };
    let bitmap_info = CGBitmapInfo(CGImageByteOrderInfo::Order32Little.0 | alpha);
    unsafe {
        CGImage::new(
            width as usize,
            height as usize,
            8,
            32,
            bytes_per_row,
            Some(color_space),
            bitmap_info,
            Some(&provider),
            std::ptr::null(),
            false,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
}
