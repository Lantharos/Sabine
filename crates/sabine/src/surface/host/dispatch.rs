use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, delegate_noop, event_created_child,
    globals::GlobalListContents,
    protocol::{
        wl_buffer::{self, WlBuffer},
        wl_callback::{self, WlCallback},
        wl_registry::WlRegistry,
        wl_shm::{self, WlShm},
        wl_shm_pool::WlShmPool,
    },
};
use wayland_protocols::wp::{
    linux_dmabuf::zv1::client::{
        zwp_linux_buffer_params_v1::{self, ZwpLinuxBufferParamsV1},
        zwp_linux_dmabuf_v1::{self, ZwpLinuxDmabufV1},
    },
    linux_drm_syncobj::v1::client::{
        wp_linux_drm_syncobj_manager_v1::WpLinuxDrmSyncobjManagerV1,
        wp_linux_drm_syncobj_surface_v1::WpLinuxDrmSyncobjSurfaceV1,
        wp_linux_drm_syncobj_timeline_v1::WpLinuxDrmSyncobjTimelineV1,
    },
};

use super::present::Presenter;
use crate::surface::types::DmabufFormat;

delegate_noop!(Presenter: WlShmPool);
delegate_noop!(Presenter: WpLinuxDrmSyncobjManagerV1);
delegate_noop!(Presenter: WpLinuxDrmSyncobjSurfaceV1);
delegate_noop!(Presenter: WpLinuxDrmSyncobjTimelineV1);

impl Dispatch<WlRegistry, GlobalListContents> for Presenter {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlShm, ()> for Presenter {
    fn event(
        presenter: &mut Self,
        _: &WlShm,
        event: wl_shm::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_shm::Event::Format { format } = event {
            presenter.shm_formats.insert(u32::from(format));
        }
    }
}

impl Dispatch<ZwpLinuxDmabufV1, ()> for Presenter {
    fn event(
        presenter: &mut Self,
        _: &ZwpLinuxDmabufV1,
        event: zwp_linux_dmabuf_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_linux_dmabuf_v1::Event::Modifier {
            format,
            modifier_hi,
            modifier_lo,
        } = event
        {
            let modifier = u64::from(modifier_hi) << 32 | u64::from(modifier_lo);
            presenter.formats.insert(DmabufFormat { format, modifier });
        }
    }
}

impl Dispatch<ZwpLinuxBufferParamsV1, u32> for Presenter {
    fn event(
        presenter: &mut Self,
        params: &ZwpLinuxBufferParamsV1,
        event: zwp_linux_buffer_params_v1::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_linux_buffer_params_v1::Event::Created { buffer } => {
                presenter.buffer_created(*id, buffer);
            }
            zwp_linux_buffer_params_v1::Event::Failed => presenter.buffer_failed(*id),
            _ => return,
        }
        params.destroy();
    }

    event_created_child!(Presenter, ZwpLinuxBufferParamsV1, [
        zwp_linux_buffer_params_v1::EVT_CREATED_OPCODE => (WlBuffer, ()),
    ]);
}

impl Dispatch<WlBuffer, ()> for Presenter {
    fn event(
        presenter: &mut Self,
        buffer: &WlBuffer,
        event: wl_buffer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event {
            presenter.buffer_released(buffer);
        }
    }
}

impl Dispatch<WlCallback, ()> for Presenter {
    fn event(
        presenter: &mut Self,
        _: &WlCallback,
        event: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { callback_data } = event {
            presenter.frame_done(callback_data);
        }
    }
}
