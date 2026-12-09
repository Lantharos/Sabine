use std::sync::Arc;

use winit::window::Window;

use super::device::instance::SurfaceSource;
use super::{GpuRenderer, RendererError};
use crate::render::effective_scale;

/// The window a renderer presents into. It goes with the window, while the
/// renderer's device and what it holds stay for the next one.
pub(super) struct WindowTarget {
    pub(super) window: Arc<dyn Window>,
    pub(super) source: SurfaceSource,
    pub(super) surface: wgpu::Surface<'static>,
    /// The surface presented a frame that no longer matches the window, and
    /// is configured again before the next one.
    pub(super) suboptimal: bool,
    /// The page visual holds a swapchain the window's composition doesn't
    /// show yet.
    #[cfg(windows)]
    pub(super) uncommitted: bool,
}

impl WindowTarget {
    pub(super) fn new(
        window: Arc<dyn Window>,
        source: SurfaceSource,
        surface: wgpu::Surface<'static>,
    ) -> Self {
        Self {
            window,
            source,
            surface,
            suboptimal: false,
            #[cfg(windows)]
            uncommitted: false,
        }
    }

    /// Configures the surface for `config`. On Windows wgpu answers every
    /// configure, a resize too, with a new swapchain set on the page visual,
    /// and a visual Sabine owns shows it only once the composition is
    /// committed. Until then DWM keeps showing the old swapchain's last
    /// frame at its old size, so the window is committed with the first
    /// frame the new swapchain presents.
    pub(super) fn configure(&mut self, device: &wgpu::Device, config: &wgpu::SurfaceConfiguration) {
        self.suboptimal = false;
        self.surface.configure(device, config);
        #[cfg(windows)]
        {
            self.uncommitted = true;
        }
    }

    /// Shows a swapchain that just presented its first frame.
    fn presented(&mut self) {
        #[cfg(windows)]
        if std::mem::take(&mut self.uncommitted) {
            self.source.commit();
        }
    }
}

pub(super) fn select_surface_alpha_mode(
    modes: &[wgpu::CompositeAlphaMode],
    transparent: bool,
) -> Result<wgpu::CompositeAlphaMode, RendererError> {
    let preferred: &[wgpu::CompositeAlphaMode] = if transparent {
        &[
            wgpu::CompositeAlphaMode::PreMultiplied,
            wgpu::CompositeAlphaMode::PostMultiplied,
            wgpu::CompositeAlphaMode::Inherit,
            wgpu::CompositeAlphaMode::Opaque,
        ]
    } else {
        &[wgpu::CompositeAlphaMode::Opaque]
    };
    preferred_or_first(modes, preferred, "alpha modes")
}

/// Presenting never blocks the window thread: Wayland and DirectComposition
/// show the newest frame from a mailbox, and a windowed Metal layer presents
/// without waiting for the display while the window server composites it.
/// Fullscreen Metal layers can scan out directly, so they wait for vsync to
/// avoid tearing.
pub(super) fn select_present_mode(
    modes: &[wgpu::PresentMode],
    #[cfg_attr(not(target_os = "macos"), allow(unused_variables))] fullscreen: bool,
) -> Result<wgpu::PresentMode, RendererError> {
    #[cfg(target_os = "macos")]
    let preferred: &[wgpu::PresentMode] = if fullscreen {
        &[wgpu::PresentMode::Fifo]
    } else {
        &[wgpu::PresentMode::Immediate, wgpu::PresentMode::Fifo]
    };
    #[cfg(not(target_os = "macos"))]
    let preferred = &[wgpu::PresentMode::Mailbox, wgpu::PresentMode::Fifo];
    preferred_or_first(modes, preferred, "present modes")
}

/// The first of `preferred` the surface supports, or else the first it
/// supports at all.
fn preferred_or_first<T: Copy + PartialEq>(
    supported: &[T],
    preferred: &[T],
    kind: &str,
) -> Result<T, RendererError> {
    preferred
        .iter()
        .copied()
        .find(|mode| supported.contains(mode))
        .or_else(|| supported.first().copied())
        .ok_or_else(|| RendererError::Surface(format!("the surface offers no {kind}")))
}

impl GpuRenderer {
    pub fn resize(&mut self, width: u32, height: u32, scale_factor: f32) {
        if self.health.failure().is_some() {
            return;
        }
        if width == 0 || height == 0 {
            return;
        }
        let scale_factor = effective_scale(f64::from(scale_factor)) as f32;
        if self.surface_config.width == width
            && self.surface_config.height == height
            && (self.scale_factor - scale_factor).abs() < f32::EPSILON
        {
            return;
        }

        self.surface_config.width = width;
        self.surface_config.height = height;
        self.scale_factor = scale_factor;
        self.configure_surface();
    }

    /// Lets go of the window, keeping the device with its pipelines, text
    /// and images for the window the renderer presents into next.
    pub(crate) fn detach(&mut self) {
        self.target = None;
    }

    /// Presents into `window` from now on, with what the device already
    /// holds.
    pub(crate) fn attach(&mut self, window: Arc<dyn Window>) -> Result<(), RendererError> {
        self.check_device()?;
        let source = SurfaceSource::new(window.clone())?;
        let surface = source.create(&self.instance)?;
        let size = window.surface_size();
        self.surface_config.width = size.width.max(1);
        self.surface_config.height = size.height.max(1);
        self.scale_factor = effective_scale(window.scale_factor()) as f32;
        let mut target = WindowTarget::new(window, source, surface);
        target.configure(&self.device, &self.surface_config);
        self.target = Some(target);
        Ok(())
    }

    fn configure_surface(&mut self) {
        if let Some(target) = &mut self.target {
            target.configure(&self.device, &self.surface_config);
        }
    }

    /// The texture to draw the next frame into, or none when no frame can
    /// show now. A window the system hides draws again once it shows.
    pub(super) fn acquire_surface_texture(
        &mut self,
    ) -> Result<Option<wgpu::SurfaceTexture>, RendererError> {
        let Some(target) = &mut self.target else {
            return Ok(None);
        };
        if target.suboptimal {
            target.configure(&self.device, &self.surface_config);
        }
        for attempt in 0..3 {
            match target.surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(frame) => return Ok(Some(frame)),
                wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                    target.suboptimal = true;
                    return Ok(Some(frame));
                }
                wgpu::CurrentSurfaceTexture::Occluded => return Ok(None),
                wgpu::CurrentSurfaceTexture::Timeout => {
                    target.window.request_redraw();
                    return Ok(None);
                }
                wgpu::CurrentSurfaceTexture::Outdated => {
                    target.configure(&self.device, &self.surface_config);
                    if attempt + 1 == 3 {
                        target.window.request_redraw();
                        return Ok(None);
                    }
                }
                wgpu::CurrentSurfaceTexture::Lost => {
                    target.surface = target.source.create(&self.instance)?;
                    target.configure(&self.device, &self.surface_config);
                    if attempt + 1 == 3 {
                        target.window.request_redraw();
                        return Ok(None);
                    }
                }
                wgpu::CurrentSurfaceTexture::Validation => {
                    return Err(RendererError::SurfaceValidation);
                }
            }
        }
        Ok(None)
    }

    /// Shows `frame` in the window it was drawn for.
    pub(super) fn present(&mut self, frame: wgpu::SurfaceTexture) {
        if let Some(target) = &self.target {
            target.window.pre_present_notify();
        }
        self.queue.present(frame);
        if let Some(target) = &mut self.target {
            target.presented();
        }
    }
}

#[cfg(target_os = "macos")]
impl GpuRenderer {
    pub(crate) fn set_fullscreen(&mut self, fullscreen: bool) {
        let Ok(present_mode) = select_present_mode(&self.present_modes, fullscreen) else {
            return;
        };
        if present_mode != self.surface_config.present_mode {
            self.surface_config.present_mode = present_mode;
            self.configure_surface();
        }
    }
}
