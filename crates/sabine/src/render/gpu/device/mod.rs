pub(in crate::render::gpu) mod health;
pub(in crate::render::gpu) mod instance;
#[cfg(target_os = "linux")]
mod producer_linux;
pub(in crate::render::gpu) mod retirement;
pub(in crate::render::gpu) mod shared;

#[cfg(target_os = "linux")]
pub(in crate::render::gpu) use producer_linux::{ProducerWaits, imports_dmabuf, open_device};
pub(in crate::render::gpu) use shared::SharedGpu;
