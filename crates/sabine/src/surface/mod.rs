//! Native surfaces: holes a page places that the app fills with its own
//! frames, dma-bufs or shared memory shown beneath the page without copies.

mod claims;
mod host;
mod native;
mod socket;
mod types;
mod wire;

pub(crate) use claims::{SurfaceClaims, serve, take_host_end};
pub(crate) use host::{Notice, SurfaceHost, SurfaceOptions};
pub use native::{NativeSurface, SurfaceBuffer, SurfaceTimeline};
pub use types::{
    Damage, DmabufFormat, DmabufPlane, ScrollDelta, SurfaceDmabuf, SurfaceEvent, SurfaceShm,
    SyncPoint,
};
