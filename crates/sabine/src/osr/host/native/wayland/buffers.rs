use std::{os::fd::AsFd, sync::Arc};

use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_protocols::wp::linux_dmabuf::zv1::client::zwp_linux_buffer_params_v1;

use super::DmabufFrame;
use super::worker::State;
use crate::osr::accel::Dmabuf;
use crate::osr::control::SlotRelease;

const CEF_COLOR_TYPE_RGBA_8888: u32 = 0;
const CEF_COLOR_TYPE_BGRA_8888: u32 = 1;

const DRM_FORMAT_XRGB8888: u32 = u32::from_le_bytes(*b"XR24");
const DRM_FORMAT_XBGR8888: u32 = u32::from_le_bytes(*b"XB24");
const DRM_FORMAT_ARGB8888: u32 = u32::from_le_bytes(*b"AR24");
const DRM_FORMAT_ABGR8888: u32 = u32::from_le_bytes(*b"AB24");

/// The compositor's buffer for one of the browser's dma-bufs, holding the
/// slot of the frame it shows until the compositor gives the buffer back.
pub(super) struct DmabufBuffer {
    pub(super) buffer: WlBuffer,
    pub(super) release: Option<SlotRelease>,
    dmabuf: Arc<Dmabuf>,
}

impl State {
    /// Asks the compositor to import a frame's dma-buf, unless it already
    /// does. Returns whether the import is under way.
    pub(super) fn import_dmabuf(&mut self, frame: &DmabufFrame) -> bool {
        let Some(dmabuf_global) = &self.dmabuf else {
            self.fail_dmabuf("the compositor does not support linux-dmabuf".to_string());
            return false;
        };
        let format = match drm_format(frame.format, frame.transparent) {
            Ok(format) => format,
            Err(error) => {
                self.fail_dmabuf(error);
                return false;
            }
        };
        if !self.modifiers.contains(&(format, frame.dmabuf.modifier)) {
            self.fail_dmabuf(format!(
                "the compositor cannot import format {format:#x} with modifier {:#x}",
                frame.dmabuf.modifier
            ));
            return false;
        }
        if self.creating.contains_key(&frame.resource_id) {
            return true;
        }
        let dmabuf = &frame.dmabuf;
        let params = dmabuf_global.create_params(&self.handle, frame.resource_id);
        params.add(
            dmabuf.fd.as_fd(),
            0,
            dmabuf.offset,
            dmabuf.stride,
            (dmabuf.modifier >> 32) as u32,
            dmabuf.modifier as u32,
        );
        params.create(
            dmabuf.width as i32,
            dmabuf.height as i32,
            format,
            zwp_linux_buffer_params_v1::Flags::empty(),
        );
        self.creating
            .insert(frame.resource_id, Arc::clone(&frame.dmabuf));
        true
    }

    /// Lets go of the buffers of dma-bufs the browser retired, once the
    /// compositor gave them back.
    pub(super) fn forget_retired_buffers(&mut self) {
        self.dmabuf_buffers.retain(|_, buffer| {
            let retired = Arc::strong_count(&buffer.dmabuf) == 1 && buffer.release.is_none();
            if retired {
                buffer.buffer.destroy();
            }
            !retired
        });
    }

    pub(super) fn buffer_created(&mut self, resource_id: u64, buffer: WlBuffer) {
        let Some(dmabuf) = self.creating.remove(&resource_id) else {
            buffer.destroy();
            return;
        };
        self.dmabuf_buffers.insert(
            resource_id,
            DmabufBuffer {
                buffer,
                release: None,
                dmabuf,
            },
        );
        self.show_waiting_for(resource_id);
    }

    pub(super) fn buffer_failed(&mut self, resource_id: u64) {
        self.creating.remove(&resource_id);
        self.drop_waiting_for(resource_id);
        self.fail_dmabuf("the compositor could not import the page's dma-buf".to_string());
    }

    pub(super) fn buffer_released(&mut self, released: &WlBuffer) {
        if let Some(buffer) = self
            .dmabuf_buffers
            .values_mut()
            .find(|buffer| &buffer.buffer == released)
        {
            buffer.release = None;
            self.forget_retired_buffers();
            return;
        }
        self.release_shm(released);
    }
}

fn drm_format(color_type: u32, transparent: bool) -> Result<u32, String> {
    let bgra = match color_type {
        CEF_COLOR_TYPE_BGRA_8888 => true,
        CEF_COLOR_TYPE_RGBA_8888 => false,
        other => return Err(format!("unsupported frame color format {other}")),
    };
    Ok(match (bgra, transparent) {
        (true, false) => DRM_FORMAT_XRGB8888,
        (false, false) => DRM_FORMAT_XBGR8888,
        (true, true) => DRM_FORMAT_ARGB8888,
        (false, true) => DRM_FORMAT_ABGR8888,
    })
}
