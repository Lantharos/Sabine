#[cfg(windows)]
mod d3d12;
#[cfg(target_os = "linux")]
mod dmabuf;
#[cfg(target_os = "macos")]
mod iosurface;

#[cfg(windows)]
pub(crate) use d3d12::SharedHandle;
#[cfg(target_os = "linux")]
pub(crate) use dmabuf::{Dmabuf, Dmabufs};
#[cfg(target_os = "macos")]
pub(crate) use iosurface::{SharedSurface, SurfaceBroker, SurfaceCache, SurfaceRegistry};

#[cfg(windows)]
pub(crate) type SharedResource = std::sync::Arc<d3d12::SharedHandle>;
#[cfg(target_os = "linux")]
pub(crate) type SharedResource = std::sync::Arc<Dmabuf>;
#[cfg(target_os = "macos")]
pub(crate) type SharedResource = SharedSurface;
