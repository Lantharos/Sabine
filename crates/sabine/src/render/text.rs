use std::sync::{LazyLock, Mutex, MutexGuard};

use cosmic_text::{Align, Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Weight, Wrap};

use crate::render::{TextFont, TextWeight};

/// The system's fonts, found once for the whole process. Finding them reads
/// every font the system has, so it starts on its own thread as the window
/// host launches, and text drawn before it is done waits for it.
static FONTS: LazyLock<Mutex<FontSystem>> = LazyLock::new(|| Mutex::new(FontSystem::new()));

/// Starts finding the system's fonts in the background.
pub(crate) fn load_fonts() {
    let _ = std::thread::Builder::new()
        .name("sabine-fonts".to_string())
        .spawn(|| LazyLock::force(&FONTS));
}

pub(crate) fn fonts() -> MutexGuard<'static, FontSystem> {
    FONTS.lock().unwrap_or_else(|error| error.into_inner())
}

pub(crate) fn attrs(family: Option<&'static str>, weight: TextWeight) -> Attrs<'static> {
    Attrs::new()
        .family(family.map_or(Family::SansSerif, Family::Name))
        .weight(match weight {
            TextWeight::Regular => Weight::NORMAL,
            TextWeight::Semibold => Weight::SEMIBOLD,
            #[cfg(not(target_os = "macos"))]
            TextWeight::Bold => Weight::BOLD,
        })
}

pub(crate) fn shape_buffer(
    font_system: &mut FontSystem,
    text: &str,
    font: TextFont,
    line_height: f32,
    width: Option<f32>,
    height: Option<f32>,
    align: Option<Align>,
) -> Buffer {
    let mut buffer = Buffer::new(font_system, Metrics::new(font.size, line_height));
    buffer.set_size(width, height);
    buffer.set_wrap(Wrap::WordOrGlyph);
    buffer.set_text(
        text,
        &attrs(font.family, font.weight),
        Shaping::Advanced,
        align,
    );
    buffer.shape_until_scroll(font_system, false);
    buffer
}

/// The width `text` takes on one line in logical pixels.
pub(crate) fn measure_text(text: &str, font: TextFont) -> f32 {
    let mut font_system = fonts();
    shape_buffer(&mut font_system, text, font, font.size, None, None, None)
        .layout_runs()
        .map(|run| run.line_w)
        .fold(0.0, f32::max)
}

/// The height `text` takes wrapped to `width` logical pixels.
#[cfg(not(target_os = "macos"))]
pub(crate) fn measure_text_height(text: &str, font: TextFont, line_height: f32, width: f32) -> f32 {
    let mut font_system = fonts();
    shape_buffer(
        &mut font_system,
        text,
        font,
        line_height,
        Some(width),
        None,
        None,
    )
    .layout_runs()
    .count() as f32
        * line_height
}

/// Where each character of `text` starts on one line, by its byte offset,
/// ending with the offset and width of the whole text.
#[cfg(not(target_os = "macos"))]
pub(crate) fn measure_text_offsets(text: &str, font: TextFont) -> Vec<(usize, f32)> {
    let mut font_system = fonts();
    let buffer = shape_buffer(&mut font_system, text, font, font.size, None, None, None);
    let mut offsets = Vec::with_capacity(text.len() + 1);
    let mut end = 0.0_f32;
    for glyph in buffer.layout_runs().flat_map(|run| run.glyphs.iter()) {
        offsets.push((glyph.start, glyph.x));
        end = end.max(glyph.x + glyph.w);
    }
    offsets.sort_by_key(|(start, _)| *start);
    offsets.dedup_by_key(|(start, _)| *start);
    offsets.push((text.len(), end));
    offsets
}
