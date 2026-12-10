use crate::render::gpu::GpuRenderer;
use crate::render::{BgraImage, ImageId};

/// The visible part of an image on its way back from the GPU.
struct Readback {
    buffer: wgpu::Buffer,
    width: u32,
    height: u32,
    padded_row_bytes: u32,
    rgba: bool,
}

impl Readback {
    fn finish(&self) -> Option<BgraImage> {
        let mapped = self.buffer.slice(..).get_mapped_range().ok()?;
        let row_bytes = self.width as usize * 4;
        let mut bytes = Vec::with_capacity(row_bytes * self.height as usize);
        for row in mapped.chunks_exact(self.padded_row_bytes as usize) {
            bytes.extend_from_slice(&row[..row_bytes]);
        }
        if self.rgba {
            for pixel in bytes.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
        }
        Some(BgraImage {
            width: self.width,
            height: self.height,
            bytes,
        })
    }
}

impl GpuRenderer {
    /// Copies the visible part of image `id` back from the GPU and hands it
    /// to `done` once it is there, on the thread that waits for the GPU.
    pub(crate) fn read_bgra_image_later(
        &mut self,
        id: &ImageId,
        done: impl FnOnce(Option<BgraImage>) + Send + 'static,
    ) {
        let Some(readback) = self.start_readback(id) else {
            done(None);
            return;
        };
        let buffer = readback.buffer.clone();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                done(result.ok().and_then(|()| readback.finish()));
            });
        self.shared.submission_poller.notify();
    }

    fn start_readback(&mut self, id: &ImageId) -> Option<Readback> {
        if self.check_device().is_err() {
            return None;
        }
        let entry = self.texture_cache.get(id)?;
        let (width, height) = (entry.width, entry.height);
        let padded_row_bytes = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sabine-image-readback"),
            size: u64::from(padded_row_bytes) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("sabine-image-readback"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &entry.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: entry.origin.0,
                    y: entry.origin.1,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row_bytes),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([encoder.finish()]);
        #[cfg(target_os = "linux")]
        if let Some(waits) = &mut self.producer_waits {
            waits.submitted();
        }
        let rgba = matches!(
            entry.texture.format(),
            wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb
        );
        Some(Readback {
            buffer,
            width,
            height,
            padded_row_bytes,
            rgba,
        })
    }
}
