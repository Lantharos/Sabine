mod bgra;
#[cfg(windows)]
mod composition;
pub(crate) mod cpu;
mod display_list;
#[cfg(not(target_os = "linux"))]
mod gpu;
mod pixel_rect;
#[cfg(not(target_os = "linux"))]
mod rect_pipeline;
pub(crate) mod text;

pub(crate) use bgra::{BgraImage, BgraRect};
#[cfg(windows)]
pub(crate) use composition::Composition;
pub use display_list::{
    DisplayCommand, DisplayList, ImageCommand, ImageId, LineCommand, RectCommand,
    RoundedRectCommand, TextAlign, TextCommand, TextFont, TextWeight,
};
#[cfg(not(target_os = "linux"))]
pub(crate) use gpu::ExternalSlot;
#[cfg(not(target_os = "linux"))]
pub use gpu::{GpuRenderer, RendererError};
pub(crate) use pixel_rect::PixelRect;
pub(crate) use text::load_fonts;

/// Chromium accepts device scale factors down to a quarter; the window host
/// converts between physical and logical pixels with the same bound so both
/// sides agree on the page size.
const MIN_SCALE_FACTOR: f64 = 0.25;

pub(crate) fn effective_scale(scale: f64) -> f64 {
    scale.max(MIN_SCALE_FACTOR)
}
