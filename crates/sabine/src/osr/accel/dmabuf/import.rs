use wgpu::hal::api::Vulkan;

use crate::osr::accel::texture_format;
use crate::osr::protocol::OsrAccelFrame;

/// Wrap the host's copy of a frame as a texture on wgpu's Vulkan device,
/// sampling the shared memory directly.
pub(crate) fn import_dmabuf(
    device: &wgpu::Device,
    frame: &OsrAccelFrame,
) -> Result<wgpu::Texture, String> {
    let dmabuf = frame
        .resource
        .as_ref()
        .ok_or("the browser host did not share this frame's dma-buf")?;
    let format = texture_format(frame.format)?;
    if (dmabuf.width, dmabuf.height) != (frame.coded_width, frame.coded_height) {
        return Err(format!(
            "the dma-buf is {}x{}, not the {}x{} its frame names",
            dmabuf.width, dmabuf.height, frame.coded_width, frame.coded_height
        ));
    }
    let size = wgpu::Extent3d {
        width: dmabuf.width,
        height: dmabuf.height,
        depth_or_array_layers: 1,
    };
    let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC;
    let fd = dmabuf
        .fd
        .try_clone()
        .map_err(|error| format!("could not duplicate the dma-buf: {error}"))?;
    let hal_texture = {
        let hal_device = unsafe { device.as_hal::<Vulkan>() }.ok_or("wgpu device is not Vulkan")?;
        unsafe {
            hal_device.texture_from_dmabuf_fd(
                fd,
                &wgpu::hal::TextureDescriptor {
                    label: Some("sabine-osr-dmabuf"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUses::RESOURCE | wgpu::TextureUses::COPY_SRC,
                    memory_flags: wgpu::hal::MemoryFlags::empty(),
                    view_formats: Vec::new(),
                    texture_binding_view_dimension: None,
                },
                dmabuf.modifier,
                u64::from(dmabuf.stride),
                u64::from(dmabuf.offset),
            )
        }
        .map_err(|error| format!("Vulkan could not import the dma-buf: {error}"))?
    };
    Ok(unsafe {
        device.create_texture_from_hal::<Vulkan>(
            hal_texture,
            &wgpu::TextureDescriptor {
                label: Some("sabine-osr-dmabuf"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
            wgpu::TextureUses::empty(),
            true,
        )
    })
}
