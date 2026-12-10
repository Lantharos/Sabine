#![allow(dead_code)]

use std::collections::HashMap;

use cosmic_text::{Align, SwashCache, SwashContent};

use crate::render::{
    BgraImage, DisplayCommand, DisplayList, ImageCommand, ImageId, LineCommand, RectCommand,
    RoundedRectCommand, TextAlign, TextCommand, TextFont, text,
};
use crate::window::style::Color;

/// CPU 2D rasterizer for Sabine's `DisplayList` (backdrops, rounded cutouts,
/// titlebar chrome, tooltips, popup menus, permission prompts, JS sheets,
/// loading splashes, and software-painted browser surfaces).
///
/// Output pixels are premultiplied BGRA8 (`[b, g, r, a]`), matching Wayland
/// `WL_SHM_FORMAT_ARGB8888`, Windows `DXGI_FORMAT_B8G8R8A8_UNORM`, and macOS
/// `kCGBitmapByteOrder32Little | kCGImageAlphaPremultipliedFirst`.
pub(crate) struct CpuRasterizer {
    swash_cache: SwashCache,
    pixels: Vec<u8>,
    width: u32,
    height: u32,
}

impl Default for CpuRasterizer {
    fn default() -> Self {
        Self::new()
    }
}

impl CpuRasterizer {
    pub(crate) fn new() -> Self {
        Self {
            swash_cache: SwashCache::new(),
            pixels: Vec::new(),
            width: 0,
            height: 0,
        }
    }

    pub(crate) fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub(crate) fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Rasterizes `display_list` into the internal premultiplied BGRA8 buffer
    /// at `(width, height)` physical pixels and logical-to-physical `scale`.
    pub(crate) fn render(
        &mut self,
        display_list: &DisplayList,
        images: &HashMap<ImageId, BgraImage>,
        width: u32,
        height: u32,
        scale: f32,
    ) {
        self.width = width;
        self.height = height;
        let len = (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(4);
        self.pixels.resize(len, 0);
        if width == 0 || height == 0 {
            return;
        }
        clear_bgra(&mut self.pixels, display_list.background);

        for command in &display_list.commands {
            match command {
                DisplayCommand::Rect(rect) => {
                    draw_rect(&mut self.pixels, width, height, rect, scale);
                }
                DisplayCommand::RoundedRect(rect) => {
                    draw_rounded_rect(&mut self.pixels, width, height, rect, scale, false);
                }
                DisplayCommand::Cutout(rect) => {
                    draw_rounded_rect(&mut self.pixels, width, height, rect, scale, true);
                }
                DisplayCommand::Line(line) => {
                    draw_line(&mut self.pixels, width, height, line, scale);
                }
                DisplayCommand::Image(image) => {
                    if let Some(source) = images.get(&image.id) {
                        draw_image(&mut self.pixels, width, height, image, source);
                    }
                }
                DisplayCommand::Text(text_cmd) => {
                    draw_text(
                        &mut self.pixels,
                        width,
                        height,
                        text_cmd,
                        scale,
                        &mut self.swash_cache,
                    );
                }
            }
        }
    }
}

fn to_u8(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn premultiplied_bgra(color: Color) -> [u8; 4] {
    let a = color.a.clamp(0.0, 1.0);
    [
        to_u8(color.b * a),
        to_u8(color.g * a),
        to_u8(color.r * a),
        to_u8(a),
    ]
}

fn clear_bgra(pixels: &mut [u8], color: Color) {
    let bgra = premultiplied_bgra(color);
    if bgra == [0, 0, 0, 0] {
        pixels.fill(0);
        return;
    }
    for chunk in pixels.as_chunks_mut::<4>().0 {
        chunk.copy_from_slice(&bgra);
    }
}

/// Premultiplied source-over blend of straight `(r, g, b)` with effective
/// alpha `alpha` (`0.0..=1.0`) onto premultiplied BGRA8 `dst`.
#[inline]
fn blend_over_straight(dst: &mut [u8], r: f32, g: f32, b: f32, alpha: f32) {
    if alpha <= 0.0 {
        return;
    }
    if alpha >= 1.0 - 1.0 / 512.0 {
        dst[0] = to_u8(b);
        dst[1] = to_u8(g);
        dst[2] = to_u8(r);
        dst[3] = 255;
        return;
    }
    let inv = 1.0 - alpha;
    let sr = r * alpha;
    let sg = g * alpha;
    let sb = b * alpha;
    dst[0] = to_u8(sb + f32::from(dst[0]) / 255.0 * inv);
    dst[1] = to_u8(sg + f32::from(dst[1]) / 255.0 * inv);
    dst[2] = to_u8(sr + f32::from(dst[2]) / 255.0 * inv);
    dst[3] = to_u8(alpha + f32::from(dst[3]) / 255.0 * inv);
}

/// Premultiplied source-over blend of premultiplied BGRA8 `src` onto `dst`.
#[inline]
fn blend_over_premul_bgra(dst: &mut [u8], src: [u8; 4]) {
    let sa = src[3];
    if sa == 0 {
        return;
    }
    if sa == 255 {
        dst.copy_from_slice(&src);
        return;
    }
    let inv = 255 - u32::from(sa);
    dst[0] = (u32::from(src[0]) + (u32::from(dst[0]) * inv + 127) / 255).min(255) as u8;
    dst[1] = (u32::from(src[1]) + (u32::from(dst[1]) * inv + 127) / 255).min(255) as u8;
    dst[2] = (u32::from(src[2]) + (u32::from(dst[2]) * inv + 127) / 255).min(255) as u8;
    dst[3] = (u32::from(sa) + (u32::from(dst[3]) * inv + 127) / 255).min(255) as u8;
}

/// `CUTOUT_BLENDING`: multiplies premultiplied destination by `(1 - coverage)`.
#[inline]
fn blend_cutout(dst: &mut [u8], coverage: f32) {
    if coverage <= 0.0 {
        return;
    }
    if coverage >= 1.0 - 1.0 / 512.0 {
        dst.copy_from_slice(&[0, 0, 0, 0]);
        return;
    }
    let inv = 1.0 - coverage;
    dst[0] = (f32::from(dst[0]) * inv).round() as u8;
    dst[1] = (f32::from(dst[1]) * inv).round() as u8;
    dst[2] = (f32::from(dst[2]) * inv).round() as u8;
    dst[3] = (f32::from(dst[3]) * inv).round() as u8;
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn clip_bounds(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    width: u32,
    height: u32,
) -> Option<(u32, u32, u32, u32)> {
    let left = x0.floor().max(0.0) as u32;
    let top = y0.floor().max(0.0) as u32;
    let right = x1.ceil().max(0.0).min(width as f32) as u32;
    let bottom = y1.ceil().max(0.0).min(height as f32) as u32;
    (left < right && top < bottom).then_some((left, top, right, bottom))
}

fn draw_rect(pixels: &mut [u8], width: u32, height: u32, rect: &RectCommand, scale: f32) {
    if rect.width <= 0.0 || rect.height <= 0.0 || rect.color.a <= 0.0 {
        return;
    }
    let x0 = rect.x * scale;
    let y0 = rect.y * scale;
    let x1 = (rect.x + rect.width) * scale;
    let y1 = (rect.y + rect.height) * scale;
    let Some((left, top, right, bottom)) = clip_bounds(x0, y0, x1, y1, width, height) else {
        return;
    };
    let stride = width as usize * 4;
    let opaque = rect.color.a >= 1.0 - 1.0 / 512.0;
    let bgra = premultiplied_bgra(rect.color);
    for py in top..bottom {
        let cy = py as f32 + 0.5;
        let row_cov = ((y1 - cy).min(cy - y0) + 0.5).clamp(0.0, 1.0);
        if row_cov <= 0.0 {
            continue;
        }
        let row = &mut pixels[py as usize * stride..];
        for px in left..right {
            let cx = px as f32 + 0.5;
            let col_cov = ((x1 - cx).min(cx - x0) + 0.5).clamp(0.0, 1.0);
            let cov = row_cov * col_cov;
            if cov <= 0.0 {
                continue;
            }
            let offset = px as usize * 4;
            if opaque && cov >= 1.0 - 1.0 / 512.0 {
                row[offset..offset + 4].copy_from_slice(&bgra);
            } else {
                blend_over_straight(
                    &mut row[offset..offset + 4],
                    rect.color.r,
                    rect.color.g,
                    rect.color.b,
                    rect.color.a * cov,
                );
            }
        }
    }
}

/// Exact CPU equivalent of `rounded_rect.wgsl` + `CUTOUT_BLENDING`.
fn draw_rounded_rect(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    rect: &RoundedRectCommand,
    scale: f32,
    cutout: bool,
) {
    if rect.width <= 0.0 || rect.height <= 0.0 || rect.color.a <= 0.0 {
        return;
    }
    let x0 = rect.x * scale;
    let y0 = rect.y * scale;
    let w = rect.width * scale;
    let h = rect.height * scale;
    let radius = (rect.radius * scale).min(w.min(h) * 0.5).max(0.0);
    let Some((left, top, right, bottom)) = clip_bounds(
        x0 - 1.0,
        y0 - 1.0,
        x0 + w + 1.0,
        y0 + h + 1.0,
        width,
        height,
    ) else {
        return;
    };
    let half_w = w * 0.5;
    let half_h = h * 0.5;
    let stride = width as usize * 4;
    let opaque = !cutout && rect.color.a >= 1.0 - 1.0 / 512.0;
    let bgra = premultiplied_bgra(rect.color);

    for py in top..bottom {
        let ly = (py as f32 + 0.5) - y0;
        let cy = (ly - half_h).abs() - half_h + radius;
        let row = &mut pixels[py as usize * stride..];
        for px in left..right {
            let lx = (px as f32 + 0.5) - x0;
            let alpha = if radius <= 0.0 {
                if lx >= 0.0 && lx <= w && ly >= 0.0 && ly <= h {
                    1.0
                } else {
                    0.0
                }
            } else {
                let cx = (lx - half_w).abs() - half_w + radius;
                let outside = cx.max(0.0).hypot(cy.max(0.0));
                let inside = cx.max(cy).min(0.0);
                let distance = outside + inside - radius;
                1.0 - smoothstep(0.0, 1.0, distance)
            };
            if alpha <= 0.0 {
                continue;
            }
            let offset = px as usize * 4;
            if cutout {
                blend_cutout(&mut row[offset..offset + 4], rect.color.a * alpha);
            } else if opaque && alpha >= 1.0 - 1.0 / 512.0 {
                row[offset..offset + 4].copy_from_slice(&bgra);
            } else {
                blend_over_straight(
                    &mut row[offset..offset + 4],
                    rect.color.r,
                    rect.color.g,
                    rect.color.b,
                    rect.color.a * alpha,
                );
            }
        }
    }
}

fn draw_line(pixels: &mut [u8], width: u32, height: u32, line: &LineCommand, scale: f32) {
    if line.width <= 0.0 || line.color.a <= 0.0 {
        return;
    }
    let ax = line.from[0] * scale;
    let ay = line.from[1] * scale;
    let bx = line.to[0] * scale;
    let by = line.to[1] * scale;
    let half_w = line.width * scale * 0.5;
    let pad = half_w + 1.5;
    let Some((left, top, right, bottom)) = clip_bounds(
        ax.min(bx) - pad,
        ay.min(by) - pad,
        ax.max(bx) + pad,
        ay.max(by) + pad,
        width,
        height,
    ) else {
        return;
    };
    let dx = bx - ax;
    let dy = by - ay;
    let len_sq = dx * dx + dy * dy;
    let stride = width as usize * 4;

    for py in top..bottom {
        let py_f = py as f32 + 0.5;
        let row = &mut pixels[py as usize * stride..];
        for px in left..right {
            let px_f = px as f32 + 0.5;
            let t = if len_sq > 0.0 {
                (((px_f - ax) * dx + (py_f - ay) * dy) / len_sq).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let dist = (px_f - (ax + t * dx)).hypot(py_f - (ay + t * dy)) - half_w;
            let alpha = 1.0 - smoothstep(0.0, 1.0, dist);
            if alpha <= 0.0 {
                continue;
            }
            let offset = px as usize * 4;
            blend_over_straight(
                &mut row[offset..offset + 4],
                line.color.r,
                line.color.g,
                line.color.b,
                line.color.a * alpha,
            );
        }
    }
}

fn draw_image(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    command: &ImageCommand,
    source: &BgraImage,
) {
    if command.width == 0 || command.height == 0 || source.width == 0 || source.height == 0 {
        return;
    }
    let copy_w = command.width.min(source.width) as i32;
    let copy_h = command.height.min(source.height) as i32;
    let start_x = command.x.max(0);
    let start_y = command.y.max(0);
    let end_x = (command.x + copy_w).min(width as i32);
    let end_y = (command.y + copy_h).min(height as i32);
    if start_x >= end_x || start_y >= end_y {
        return;
    }
    let dst_stride = width as usize * 4;
    let src_stride = source.width as usize * 4;
    for dy in start_y..end_y {
        let sy = (dy - command.y) as usize;
        let dst_row = &mut pixels[dy as usize * dst_stride..];
        let src_row = &source.bytes[sy * src_stride..];
        for dx in start_x..end_x {
            let sx = (dx - command.x) as usize;
            let src_off = sx * 4;
            let dst_off = dx as usize * 4;
            let pixel = [
                src_row[src_off],
                src_row[src_off + 1],
                src_row[src_off + 2],
                src_row[src_off + 3],
            ];
            blend_over_premul_bgra(&mut dst_row[dst_off..dst_off + 4], pixel);
        }
    }
}

fn draw_text(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    command: &TextCommand,
    scale: f32,
    swash_cache: &mut SwashCache,
) {
    if command.text.is_empty()
        || command.color.a <= 0.0
        || command.width <= 0.0
        || command.height <= 0.0
    {
        return;
    }
    let left_f = command.x * scale;
    let top_f = command.y * scale;
    let clip_left = (left_f as i32).max(0);
    let clip_top = (top_f as i32).max(0);
    let clip_right = (((command.x + command.width) * scale) as i32).min(width as i32);
    let clip_bottom = (((command.y + command.height) * scale) as i32).min(height as i32);
    if clip_left >= clip_right || clip_top >= clip_bottom {
        return;
    }

    let font = TextFont {
        family: command.family,
        size: command.size * scale,
        weight: command.weight,
    };
    let align = match command.align {
        TextAlign::Left => Align::Left,
        TextAlign::Center => Align::Center,
        TextAlign::Right => Align::Right,
    };

    let mut font_system = text::fonts();
    let buffer = text::shape_buffer(
        &mut font_system,
        &command.text,
        font,
        command.line_height * scale,
        Some(command.width * scale),
        Some(command.height * scale),
        Some(align),
    );
    let stride = width as usize * 4;

    for run in buffer.layout_runs() {
        for glyph in run.glyphs.iter() {
            let physical = glyph.physical((left_f, top_f + run.line_y), 1.0);
            let Some(image) = swash_cache.get_image(&mut font_system, physical.cache_key) else {
                continue;
            };
            let gx = physical.x + image.placement.left;
            let gy = physical.y - image.placement.top;
            let gw = image.placement.width as i32;
            let gh = image.placement.height as i32;
            if gw <= 0 || gh <= 0 {
                continue;
            }
            let x0 = gx.max(clip_left);
            let y0 = gy.max(clip_top);
            let x1 = (gx + gw).min(clip_right);
            let y1 = (gy + gh).min(clip_bottom);
            if x0 >= x1 || y0 >= y1 {
                continue;
            }
            match image.content {
                SwashContent::Mask => {
                    for py in y0..y1 {
                        let sy = (py - gy) as usize;
                        let dst_row = &mut pixels[py as usize * stride..];
                        for px in x0..x1 {
                            let sx = (px - gx) as usize;
                            let cov = image.data[sy * gw as usize + sx];
                            if cov == 0 {
                                continue;
                            }
                            let alpha = command.color.a * (f32::from(cov) / 255.0);
                            let dst_off = px as usize * 4;
                            blend_over_straight(
                                &mut dst_row[dst_off..dst_off + 4],
                                command.color.r,
                                command.color.g,
                                command.color.b,
                                alpha,
                            );
                        }
                    }
                }
                SwashContent::Color => {
                    for py in y0..y1 {
                        let sy = (py - gy) as usize;
                        let dst_row = &mut pixels[py as usize * stride..];
                        for px in x0..x1 {
                            let sx = (px - gx) as usize;
                            let src_off = (sy * gw as usize + sx) * 4;
                            let r = f32::from(image.data[src_off]) / 255.0;
                            let g = f32::from(image.data[src_off + 1]) / 255.0;
                            let b = f32::from(image.data[src_off + 2]) / 255.0;
                            let a = f32::from(image.data[src_off + 3]) / 255.0 * command.color.a;
                            let dst_off = px as usize * 4;
                            blend_over_straight(&mut dst_row[dst_off..dst_off + 4], r, g, b, a);
                        }
                    }
                }
                SwashContent::SubpixelMask => {
                    for py in y0..y1 {
                        let sy = (py - gy) as usize;
                        let dst_row = &mut pixels[py as usize * stride..];
                        for px in x0..x1 {
                            let sx = (px - gx) as usize;
                            let src_off = (sy * gw as usize + sx) * 3;
                            let cov = (u16::from(image.data[src_off])
                                + u16::from(image.data[src_off + 1])
                                + u16::from(image.data[src_off + 2]))
                                / 3;
                            if cov == 0 {
                                continue;
                            }
                            let alpha = command.color.a * (f32::from(cov as u8) / 255.0);
                            let dst_off = px as usize * 4;
                            blend_over_straight(
                                &mut dst_row[dst_off..dst_off + 4],
                                command.color.r,
                                command.color.g,
                                command.color.b,
                                alpha,
                            );
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel_at(raster: &CpuRasterizer, x: u32, y: u32) -> [u8; 4] {
        let (w, _) = raster.size();
        let off = ((y * w + x) * 4) as usize;
        raster.pixels()[off..off + 4].try_into().unwrap()
    }

    #[test]
    fn rounded_rect_and_cutout_punch_clean_alpha_hole() {
        let mut list = DisplayList::new(Color::rgba(0.0, 0.0, 0.0, 0.0));
        list.push(RectCommand {
            x: 0.0,
            y: 0.0,
            width: 32.0,
            height: 32.0,
            color: Color::rgb(1.0, 0.0, 0.0),
        });
        list.push(DisplayCommand::Cutout(RoundedRectCommand {
            x: 8.0,
            y: 8.0,
            width: 16.0,
            height: 16.0,
            radius: 4.0,
            color: Color::rgba(0.0, 0.0, 0.0, 1.0),
        }));

        let mut raster = CpuRasterizer::new();
        raster.render(&list, &HashMap::new(), 32, 32, 1.0);

        // Outside cutout stays opaque red (BGRA: [0, 0, 255, 255]).
        assert_eq!(pixel_at(&raster, 2, 2), [0, 0, 255, 255]);
        // Center of cutout is fully erased.
        assert_eq!(pixel_at(&raster, 16, 16), [0, 0, 0, 0]);
        // Rounded corner of cutout stays mostly solid red.
        assert!(pixel_at(&raster, 8, 8)[3] > 200);
    }

    #[test]
    fn line_and_image_blend_premultiplied_bgra() {
        let mut list = DisplayList::new(Color::rgba(0.0, 0.0, 0.0, 0.0));
        list.push(LineCommand {
            from: [2.0, 8.0],
            to: [14.0, 8.0],
            width: 4.0,
            color: Color::rgb(0.0, 1.0, 0.0),
        });
        list.push(ImageCommand {
            id: ImageId::Main,
            x: 10,
            y: 10,
            width: 2,
            height: 2,
        });

        let mut images = HashMap::new();
        images.insert(
            ImageId::Main,
            BgraImage {
                width: 2,
                height: 2,
                bytes: [255, 0, 0, 255].repeat(4),
            },
        );

        let mut raster = CpuRasterizer::new();
        raster.render(&list, &images, 16, 16, 1.0);

        // Line center is green (BGRA: [0, 255, 0, 255]).
        assert_eq!(pixel_at(&raster, 8, 8), [0, 255, 0, 255]);
        // Image pixel is blue (BGRA: [255, 0, 0, 255]).
        assert_eq!(pixel_at(&raster, 10, 10), [255, 0, 0, 255]);
    }
}
