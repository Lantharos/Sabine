use crate::render::{DisplayCommand, DisplayList};
use crate::window::style::Color;
use glyphon::{
    Attrs, Buffer, Cache, Family, Metrics, Resolution, Shaping, SwashCache, TextArea, TextAtlas,
    TextBounds, TextRenderer, Viewport, Weight, Wrap,
};

use crate::render::RendererError;
use crate::render::{TextAlign, TextCommand, TextFont, TextWeight};
use glyphon::cosmic_text::Align;

use super::fonts::fonts;

pub(in crate::render::gpu) struct TextRendererState {
    swash_cache: SwashCache,
    viewport: Viewport,
    atlas: TextAtlas,
    /// One renderer for each run of text the display list draws between
    /// other drawing, so text keeps its place among what covers it.
    layers: Vec<TextRenderer>,
    buffers: Vec<TextBufferEntry>,
    last_resolution: Option<Resolution>,
    last_scale: f32,
    last_layer_ends: Vec<usize>,
    needs_trim: bool,
}

struct TextBufferEntry {
    buffer: Buffer,
    command: TextCommand,
    scale: f32,
}

impl TextRendererState {
    pub(in crate::render::gpu) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Self {
        let cache = Cache::new(device);
        let viewport = Viewport::new(device, &cache);
        let atlas = TextAtlas::new(device, queue, &cache, format);
        Self {
            swash_cache: SwashCache::new(),
            viewport,
            atlas,
            layers: Vec::new(),
            buffers: Vec::new(),
            last_resolution: None,
            last_scale: 0.0,
            last_layer_ends: Vec::new(),
            needs_trim: false,
        }
    }

    /// Lays out the display list's text, split into layers that end after
    /// the text commands `layer_ends` counts.
    pub(in crate::render::gpu) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        display_list: &DisplayList,
        layer_ends: &[usize],
        scale: f32,
        resolution: Resolution,
    ) -> Result<(), RendererError> {
        let resolution_changed = self.last_resolution != Some(resolution);
        let scale_changed = (self.last_scale - scale).abs() >= f32::EPSILON;
        let layers_changed = self.last_layer_ends.as_slice() != layer_ends;
        let text_count = layer_ends.last().copied().unwrap_or_default();

        // Fast check without acquiring the global font mutex when static chrome
        // text has not changed between browser frames.
        let mut any_text_changed =
            text_count != self.buffers.len() || scale_changed || layers_changed;
        if !any_text_changed {
            for (index, command) in display_list
                .commands
                .iter()
                .filter_map(|command| match command {
                    DisplayCommand::Text(command) => Some(command),
                    _ => None,
                })
                .enumerate()
            {
                let unchanged = self.buffers.get(index).is_some_and(|entry| {
                    entry.command == *command && (entry.scale - scale).abs() < f32::EPSILON
                });
                if !unchanged {
                    any_text_changed = true;
                    break;
                }
            }
        }

        if resolution_changed {
            self.viewport.update(queue, resolution);
            self.last_resolution = Some(resolution);
        }
        if !any_text_changed && !resolution_changed {
            return Ok(());
        }

        let mut font_system = fonts();
        if any_text_changed {
            let commands = display_list
                .commands
                .iter()
                .filter_map(|command| match command {
                    DisplayCommand::Text(command) => Some(command),
                    _ => None,
                });
            for (index, command) in commands.enumerate() {
                let unchanged = self.buffers.get(index).is_some_and(|entry| {
                    entry.command == *command && (entry.scale - scale).abs() < f32::EPSILON
                });
                if unchanged {
                    continue;
                }
                let mut buffer = Buffer::new(
                    &mut font_system,
                    Metrics::new(command.size * scale, command.line_height * scale),
                );
                buffer.set_size(Some(command.width * scale), Some(command.height * scale));
                buffer.set_wrap(Wrap::WordOrGlyph);
                buffer.set_text(
                    &command.text,
                    &attrs(command.family, command.weight),
                    Shaping::Advanced,
                    Some(match command.align {
                        TextAlign::Left => Align::Left,
                        TextAlign::Center => Align::Center,
                        TextAlign::Right => Align::Right,
                    }),
                );
                buffer.shape_until_scroll(&mut font_system, false);
                let entry = TextBufferEntry {
                    buffer,
                    command: command.clone(),
                    scale,
                };
                if index < self.buffers.len() {
                    self.buffers[index] = entry;
                } else {
                    self.buffers.push(entry);
                }
            }
            self.buffers.truncate(text_count);
            self.last_scale = scale;
            self.last_layer_ends.clear();
            self.last_layer_ends.extend_from_slice(layer_ends);
        }

        let mut start = 0;
        for (layer, &end) in layer_ends.iter().enumerate() {
            if layer == self.layers.len() {
                self.layers.push(TextRenderer::new(
                    &mut self.atlas,
                    device,
                    wgpu::MultisampleState::default(),
                    None,
                ));
            }
            self.layers[layer]
                .prepare(
                    device,
                    queue,
                    &mut font_system,
                    &mut self.atlas,
                    &self.viewport,
                    text_areas(&self.buffers[start..end], scale),
                    &mut self.swash_cache,
                )
                .map_err(|error| RendererError::Text(error.to_string()))?;
            start = end;
        }
        self.needs_trim = true;
        Ok(())
    }

    pub(in crate::render::gpu) fn render<'pass>(
        &'pass self,
        layer: usize,
        pass: &mut wgpu::RenderPass<'pass>,
    ) -> Result<(), RendererError> {
        self.layers[layer]
            .render(&self.atlas, &self.viewport, pass)
            .map_err(|error| RendererError::Text(error.to_string()))
    }

    /// The width `text` takes on one line.
    pub(in crate::render::gpu) fn measure(&mut self, text: &str, font: TextFont) -> f32 {
        self.shape(text, font, font.size, None)
            .layout_runs()
            .map(|run| run.line_w)
            .fold(0.0, f32::max)
    }

    /// The height `text` takes wrapped to `width`.
    #[cfg(not(target_os = "macos"))]
    pub(in crate::render::gpu) fn measure_height(
        &mut self,
        text: &str,
        font: TextFont,
        line_height: f32,
        width: f32,
    ) -> f32 {
        self.shape(text, font, line_height, Some(width))
            .layout_runs()
            .count() as f32
            * line_height
    }

    /// Where each character of `text` starts on one line, by its byte
    /// offset, ending with the offset and width of the whole text.
    #[cfg(not(target_os = "macos"))]
    pub(in crate::render::gpu) fn measure_offsets(
        &mut self,
        text: &str,
        font: TextFont,
    ) -> Vec<(usize, f32)> {
        let buffer = self.shape(text, font, font.size, None);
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

    fn shape(
        &mut self,
        text: &str,
        font: TextFont,
        line_height: f32,
        width: Option<f32>,
    ) -> Buffer {
        let mut font_system = fonts();
        let mut buffer = Buffer::new(&mut font_system, Metrics::new(font.size, line_height));
        buffer.set_size(width, None);
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_text(
            text,
            &attrs(font.family, font.weight),
            Shaping::Advanced,
            None,
        );
        buffer.shape_until_scroll(&mut font_system, false);
        buffer
    }

    pub(in crate::render::gpu) fn trim(&mut self) {
        if std::mem::take(&mut self.needs_trim) {
            self.atlas.trim();
        }
    }
}

fn attrs(family: Option<&'static str>, weight: TextWeight) -> Attrs<'static> {
    Attrs::new()
        .family(family.map_or(Family::SansSerif, Family::Name))
        .weight(match weight {
            TextWeight::Regular => Weight::NORMAL,
            TextWeight::Semibold => Weight::SEMIBOLD,
            #[cfg(not(target_os = "macos"))]
            TextWeight::Bold => Weight::BOLD,
        })
}

fn text_areas(text_buffers: &[TextBufferEntry], scale: f32) -> impl Iterator<Item = TextArea<'_>> {
    text_buffers.iter().map(move |entry| TextArea {
        buffer: &entry.buffer,
        left: entry.command.x * scale,
        top: entry.command.y * scale,
        scale: 1.0,
        bounds: TextBounds {
            left: (entry.command.x * scale) as i32,
            top: (entry.command.y * scale) as i32,
            right: ((entry.command.x + entry.command.width) * scale) as i32,
            bottom: ((entry.command.y + entry.command.height) * scale) as i32,
        },
        default_color: to_glyphon_color(entry.command.color),
        custom_glyphs: &[],
    })
}

fn to_glyphon_color(color: Color) -> glyphon::Color {
    glyphon::Color::rgba(
        to_u8(color.r),
        to_u8(color.g),
        to_u8(color.b),
        to_u8(color.a),
    )
}

fn to_u8(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}
