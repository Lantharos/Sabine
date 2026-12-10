use std::{
    collections::HashMap,
    sync::{Arc, Mutex, Weak},
};

use super::{health::DeviceHealth, retirement::SubmissionPoller};
use crate::render::gpu::draw::SharedPipelines;

static SHARED_GPU: Mutex<Option<Weak<SharedGpu>>> = Mutex::new(None);

/// GPU device, queue, compiled pipelines, and retirement poller shared by
/// every open window in a `--sabine-osr-host` process.
///
/// Held weakly in `SHARED_GPU` so dropping the last `GpuRenderer` tears down
/// the `SubmissionPoller` and `wgpu::Device` cleanly before process exit.
pub(in crate::render::gpu) struct SharedGpu {
    pub(in crate::render::gpu) instance: wgpu::Instance,
    pub(in crate::render::gpu) adapter: wgpu::Adapter,
    pub(in crate::render::gpu) device: wgpu::Device,
    pub(in crate::render::gpu) queue: wgpu::Queue,
    pub(in crate::render::gpu) health: Arc<DeviceHealth>,
    pub(in crate::render::gpu) submission_poller: SubmissionPoller,
    #[cfg(windows)]
    pub(in crate::render::gpu) software_adapter: bool,
    pipelines: Mutex<HashMap<wgpu::TextureFormat, Arc<SharedPipelines>>>,
}

impl SharedGpu {
    pub(in crate::render::gpu) fn new(
        instance: wgpu::Instance,
        adapter: wgpu::Adapter,
        device: wgpu::Device,
        queue: wgpu::Queue,
        health: Arc<DeviceHealth>,
        submission_poller: SubmissionPoller,
    ) -> Arc<Self> {
        #[cfg(windows)]
        let software_adapter = adapter.get_info().device_type == wgpu::DeviceType::Cpu;
        let shared = Arc::new(Self {
            instance,
            adapter,
            device,
            queue,
            health,
            submission_poller,
            #[cfg(windows)]
            software_adapter,
            pipelines: Mutex::new(HashMap::new()),
        });
        *crate::lock(&SHARED_GPU) = Some(Arc::downgrade(&shared));
        shared
    }

    pub(in crate::render::gpu) fn current() -> Option<Arc<Self>> {
        let guard = crate::lock(&SHARED_GPU);
        let shared = guard.as_ref()?.upgrade()?;
        if shared.health.failure().is_some() {
            return None;
        }
        Some(shared)
    }

    pub(in crate::render::gpu) fn clear() {
        *crate::lock(&SHARED_GPU) = None;
    }

    pub(in crate::render::gpu) fn pipelines(
        &self,
        format: wgpu::TextureFormat,
    ) -> Arc<SharedPipelines> {
        let mut cache = crate::lock(&self.pipelines);
        Arc::clone(
            cache
                .entry(format)
                .or_insert_with(|| Arc::new(SharedPipelines::new(&self.device, format))),
        )
    }
}
