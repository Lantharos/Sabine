// ☢️ WARNING: RADIOACTIVE WINDOWS SLOP BELOW ☢️
//
// The Windows shared-texture path must keep its release callback until GPU
// sampling finishes. Its crop UVs describe pixel edges, not pixel centers;
// adding a half-texel inset here resamples the whole page into a blurry mess.

mod external;
mod readback;

use std::ops::Range;

use crate::render::rect_pipeline::{ImageVertex, push_image_quad};
use crate::render::{BgraRect, ImageCommand, ImageId};

use crate::render::gpu::{CachedTexture, GpuRenderer, RendererError};

pub(crate) use external::ExternalSlot;
pub(super) use external::ImportedTexture;

pub(super) struct ImageDraw {
    pub(super) bind_group: wgpu::BindGroup,
    pub(super) vertices: Range<u32>,
}

impl GpuRenderer {
    pub(crate) fn remove_image(&mut self, id: &ImageId) {
        self.retire_external_texture(id);
        self.external_imports.remove(id);
        self.texture_cache.remove(id);
    }

    pub(crate) fn has_image(&self, id: &ImageId) -> bool {
        self.texture_cache.contains_key(id)
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn holds_images(&self) -> bool {
        !self.texture_cache.is_empty()
    }

    pub(crate) fn clear_images(&mut self) {
        let releases = self
            .external_texture_releases
            .drain()
            .map(|(_, release)| release)
            .collect::<Vec<_>>();
        if !releases.is_empty() {
            self.queue.on_submitted_work_done(move || drop(releases));
            self.shared.submission_poller.notify();
        }
        self.external_imports.clear();
        self.texture_cache.clear();
    }

    /// Writes `rects` into the `size` image `id`, replacing the image's
    /// texture with a cleared one first when `size` no longer suits it.
    pub(crate) fn write_bgra_rects(
        &mut self,
        id: &ImageId,
        size: (u32, u32),
        rects: &[BgraRect<'_>],
    ) -> Result<(), RendererError> {
        self.check_device()?;
        let (width, height) = size;
        if width == 0 || height == 0 {
            return Err(RendererError::Texture(
                "dynamic image has empty size".to_string(),
            ));
        }
        if let Some(rect) = rects.iter().find(|rect| !rect.target.fits(width, height)) {
            return Err(RendererError::Texture(format!(
                "dynamic image region {:?} exceeds {width}x{height}",
                rect.target
            )));
        }
        let reused = self
            .texture_cache
            .get_mut(id)
            .filter(|entry| !entry.external)
            .is_some_and(|entry| entry.show(width, height));
        if !reused {
            self.create_dynamic_bgra_image(id.clone(), width, height);
        }
        let texture = &self.texture_cache[id].texture;
        for rect in rects {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: rect.target.x,
                        y: rect.target.y,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                rect.bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: rect.offset,
                    bytes_per_row: Some(rect.bytes_per_row),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: rect.target.width,
                    height: rect.target.height,
                    depth_or_array_layers: 1,
                },
            );
        }
        Ok(())
    }

    /// The draw for `image`, adding its quad to `vertices`, or none while its
    /// texture is not there yet.
    pub(super) fn image_draw(
        &self,
        image: &ImageCommand,
        vertices: &mut Vec<ImageVertex>,
    ) -> Option<ImageDraw> {
        let entry = self.texture_cache.get(&image.id)?;
        let vertex_start = vertices.len() as u32;
        push_image_quad(
            vertices,
            [
                image.x as f32,
                image.y as f32,
                image.width as f32,
                image.height as f32,
            ],
            entry.uv_origin,
            entry.uv_size,
        );
        Some(ImageDraw {
            bind_group: entry.bind_group.clone(),
            vertices: vertex_start..vertices.len() as u32,
        })
    }

    pub(super) fn create_dynamic_bgra_image(&mut self, id: ImageId, width: u32, height: u32) {
        self.retire_external_texture(&id);
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sabine image"),
            size: wgpu::Extent3d {
                width: texture_extent(0, width),
                height: texture_extent(0, height),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let bind_group = self.image_bind_group(&texture);
        let mut entry = CachedTexture {
            texture,
            bind_group,
            origin: (0, 0),
            width,
            height,
            uv_origin: [0.0, 0.0],
            uv_size: [1.0, 1.0],
            external: false,
        };
        entry.show(width, height);
        self.texture_cache.insert(id, entry);
    }

    pub(super) fn image_bind_group(&self, texture: &wgpu::Texture) -> wgpu::BindGroup {
        self.pipelines.image_bind_group(&self.device, texture)
    }
}

impl CachedTexture {
    /// Shows the image's top-left `width` by `height` pixels, unless its
    /// texture is too small for them or far larger than they need.
    fn show(&mut self, width: u32, height: u32) -> bool {
        let (texture_width, texture_height) = (self.texture.width(), self.texture.height());
        if texture_extent(texture_width, width) != texture_width
            || texture_extent(texture_height, height) != texture_height
        {
            return false;
        }
        self.width = width;
        self.height = height;
        self.uv_size = [
            width as f32 / texture_width as f32,
            height as f32 / texture_height as f32,
        ];
        true
    }
}

/// Image textures are allocated in steps, so an image resized a few pixels at
/// a time reuses its texture, and are only made smaller once it needs far less.
fn texture_extent(current: u32, needed: u32) -> u32 {
    const STEP: u32 = 256;
    let rounded = |extent: u32| extent.next_multiple_of(STEP);
    if needed <= current && current <= rounded(needed + needed / 2) {
        current
    } else {
        rounded(needed)
    }
}
