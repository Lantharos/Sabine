use glyphon::cosmic_text::{Align, Scroll};
use glyphon::{Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache, Wrap};

use crate::card::{Canvas, Measure, Rect};
use crate::look::{Font, Rgba, Weight};

/// Draws cards into a window's pixels on the CPU, in logical pixels scaled
/// to the window's.
pub(super) struct Raster {
    fonts: FontSystem,
    cache: SwashCache,
}

/// One frame of a window's pixels, as `0RGB` words.
pub(super) struct Frame<'a> {
    raster: &'a mut Raster,
    pixels: &'a mut [u32],
    size: (u32, u32),
    scale: f32,
}

impl Raster {
    pub(super) fn new() -> Self {
        Self {
            fonts: FontSystem::new(),
            cache: SwashCache::new(),
        }
    }

    pub(super) fn frame<'a>(
        &'a mut self,
        pixels: &'a mut [u32],
        size: (u32, u32),
        scale: f32,
    ) -> Frame<'a> {
        Frame {
            raster: self,
            pixels,
            size,
            scale,
        }
    }

    fn shape(&mut self, text: &str, font: &Font, scale: f32, width: Option<f32>) -> Buffer {
        let mut buffer = Buffer::new(
            &mut self.fonts,
            Metrics::new(font.size * scale, font.line * scale),
        );
        buffer.set_size(width.map(|width| width * scale), None);
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_text(text, &attrs(font), Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        buffer
    }
}

impl Measure for Raster {
    fn width(&mut self, text: &str, font: &Font) -> f32 {
        self.shape(text, font, 1.0, None)
            .layout_runs()
            .map(|run| run.line_w)
            .fold(0.0, f32::max)
    }

    fn height(&mut self, text: &str, font: &Font, width: f32) -> f32 {
        self.shape(text, font, 1.0, Some(width))
            .layout_runs()
            .count() as f32
            * font.line
    }
}

impl Frame<'_> {
    pub(super) fn fill(&mut self, color: Rgba) {
        self.pixels.fill(word(color));
    }

    /// Draws `text` wrapped within `rect`, scrolled down by `scroll` logical
    /// pixels, and returns how far it can scroll.
    pub(super) fn scrolled_text(
        &mut self,
        rect: Rect,
        text: &str,
        font: &Font,
        color: Rgba,
        scroll: f32,
    ) -> f32 {
        let mut buffer = self.raster.shape(text, font, self.scale, Some(rect.width));
        let content = buffer
            .layout_runs()
            .map(|run| run.line_top + run.line_height)
            .fold(0.0, f32::max)
            / self.scale;
        let max_scroll = (content - rect.height).max(0.0);
        buffer.set_scroll(Scroll::new(0, scroll.min(max_scroll) * self.scale, 0.0));
        buffer.set_size(
            Some(rect.width * self.scale),
            Some(rect.height * self.scale),
        );
        buffer.shape_until_scroll(&mut self.raster.fonts, false);
        self.draw_buffer(&mut buffer, rect, color);
        max_scroll
    }

    fn draw_buffer(&mut self, buffer: &mut Buffer, rect: Rect, color: Rgba) {
        let bounds = self.physical(rect);
        let (pixels, size) = (&mut *self.pixels, self.size);
        buffer.draw(
            &mut self.raster.fonts,
            &mut self.raster.cache,
            Color::rgba(color[0], color[1], color[2], color[3]),
            |x, y, width, height, glyph| {
                let [red, green, blue, alpha] = glyph.as_rgba();
                for py in y..y + height as i32 {
                    for px in x..x + width as i32 {
                        let (px, py) = (bounds.0 + px, bounds.1 + py);
                        if (bounds.0..bounds.2).contains(&px) && (bounds.1..bounds.3).contains(&py)
                        {
                            blend(pixels, size, px, py, [red, green, blue], alpha);
                        }
                    }
                }
            },
        );
    }

    /// `rect` in the window's pixels, as its left, top, right and bottom.
    fn physical(&self, rect: Rect) -> (i32, i32, i32, i32) {
        let at = |value: f32| (value * self.scale).round() as i32;
        (
            at(rect.x),
            at(rect.y),
            at(rect.x + rect.width),
            at(rect.y + rect.height),
        )
    }
}

impl Canvas for Frame<'_> {
    fn rect(&mut self, rect: Rect, radius: f32, color: Rgba) {
        let (left, top, right, bottom) = self.physical(rect);
        let radius = (radius * self.scale)
            .min((right - left) as f32 * 0.5)
            .min((bottom - top) as f32 * 0.5);
        let rgb = [color[0], color[1], color[2]];
        for y in top.max(0)..bottom.min(self.size.1 as i32) {
            let center_y = y as f32 + 0.5;
            for x in left.max(0)..right.min(self.size.0 as i32) {
                let coverage = corner_coverage(
                    x as f32 + 0.5,
                    center_y,
                    (left as f32, top as f32, right as f32, bottom as f32),
                    radius,
                );
                if coverage > 0.0 {
                    let alpha = (f32::from(color[3]) * coverage).round() as u8;
                    blend(self.pixels, self.size, x, y, rgb, alpha);
                }
            }
        }
    }

    fn text(&mut self, rect: Rect, text: &str, font: &Font, color: Rgba, centered: bool) {
        let mut buffer = self.raster.shape(text, font, self.scale, Some(rect.width));
        if centered {
            for line in &mut buffer.lines {
                line.set_align(Some(Align::Center));
            }
            buffer.shape_until_scroll(&mut self.raster.fonts, false);
        }
        self.draw_buffer(&mut buffer, rect, color);
    }
}

/// How much of the pixel centred on `(x, y)` lies inside the rectangle with
/// corners rounded by `radius`.
fn corner_coverage(
    x: f32,
    y: f32,
    (left, top, right, bottom): (f32, f32, f32, f32),
    radius: f32,
) -> f32 {
    let dx = (left + radius - x).max(x - (right - radius)).max(0.0);
    let dy = (top + radius - y).max(y - (bottom - radius)).max(0.0);
    if dx == 0.0 || dy == 0.0 {
        return 1.0;
    }
    (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0)
}

fn blend(pixels: &mut [u32], size: (u32, u32), x: i32, y: i32, rgb: [u8; 3], alpha: u8) {
    if x < 0 || y < 0 || x as u32 >= size.0 || y as u32 >= size.1 || alpha == 0 {
        return;
    }
    let pixel = &mut pixels[(y as u32 * size.0 + x as u32) as usize];
    let alpha = u32::from(alpha);
    let mix = |shift: u32, over: u8| {
        let under = (*pixel >> shift) & 0xFF;
        ((u32::from(over) * alpha + under * (255 - alpha)) / 255) << shift
    };
    *pixel = mix(16, rgb[0]) | mix(8, rgb[1]) | mix(0, rgb[2]);
}

fn word([red, green, blue, _]: Rgba) -> u32 {
    u32::from(red) << 16 | u32::from(green) << 8 | u32::from(blue)
}

fn attrs(font: &Font) -> Attrs<'static> {
    Attrs::new()
        .family(Family::Name(font.family))
        .weight(match font.weight {
            Weight::Regular => glyphon::Weight::NORMAL,
            Weight::Semibold => glyphon::Weight::SEMIBOLD,
            Weight::Bold => glyphon::Weight::BOLD,
        })
}
