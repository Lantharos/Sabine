use cosmic_text::{
    Align, Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache, Wrap,
};

#[derive(Debug)]
pub(crate) struct RasterText {
    font_system: FontSystem,
    cache: SwashCache,
    buffer: Buffer,
}

impl RasterText {
    pub(crate) fn new() -> Self {
        let mut font_system = FontSystem::new();
        let buffer = Buffer::new(&mut font_system, Metrics::new(14.0, 20.0));
        Self {
            font_system,
            cache: SwashCache::new(),
            buffer,
        }
    }

    pub(crate) fn draw_wrapped(
        &mut self,
        pixels: &mut [u32],
        surface: (u32, u32),
        bounds: (i32, i32, u32, u32),
        text: &str,
        size: f32,
        color: [u8; 4],
    ) {
        let (left, top, width, height) = bounds;
        self.buffer.set_metrics_and_size(
            Metrics::new(size, size + 6.0),
            Some(width as f32),
            Some(height as f32),
        );
        self.buffer.set_wrap(Wrap::WordOrGlyph);
        self.buffer.set_text(
            text,
            &Attrs::new().family(Family::SansSerif),
            Shaping::Advanced,
            Some(Align::Left),
        );
        self.buffer.draw(
            &mut self.font_system,
            &mut self.cache,
            Color::rgba(color[0], color[1], color[2], color[3]),
            |x, y, glyph_width, glyph_height, glyph_color| {
                blend_rect(
                    pixels,
                    surface,
                    (left + x, top + y, glyph_width, glyph_height),
                    glyph_color.as_rgba(),
                );
            },
        );
    }
}

pub(crate) fn blend_rect(
    pixels: &mut [u32],
    surface: (u32, u32),
    rect: (i32, i32, u32, u32),
    color: [u8; 4],
) {
    let source_alpha = u32::from(color[3]);
    if source_alpha == 0 {
        return;
    }
    let (width, height) = surface;
    let (x, y, rect_width, rect_height) = rect;
    let x0 = x.max(0) as u32;
    let y0 = y.max(0) as u32;
    let x1 = (x.saturating_add_unsigned(rect_width).max(0) as u32).min(width);
    let y1 = (y.saturating_add_unsigned(rect_height).max(0) as u32).min(height);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    if source_alpha == 255 {
        let word = (u32::from(color[0]) << 16) | (u32::from(color[1]) << 8) | u32::from(color[2]);
        for py in y0..y1 {
            let start = (py * width + x0) as usize;
            let end = (py * width + x1) as usize;
            pixels[start..end].fill(word);
        }
        return;
    }
    let inv_alpha = 255 - source_alpha;
    let sr = u32::from(color[0]) * source_alpha;
    let sg = u32::from(color[1]) * source_alpha;
    let sb = u32::from(color[2]) * source_alpha;
    for py in y0..y1 {
        let row = (py * width) as usize;
        for px in x0..x1 {
            let pixel = &mut pixels[row + px as usize];
            let under = *pixel;
            let r = (sr + ((under >> 16) & 0xFF) * inv_alpha) / 255;
            let g = (sg + ((under >> 8) & 0xFF) * inv_alpha) / 255;
            let b = (sb + (under & 0xFF) * inv_alpha) / 255;
            *pixel = (r << 16) | (g << 8) | b;
        }
    }
}
