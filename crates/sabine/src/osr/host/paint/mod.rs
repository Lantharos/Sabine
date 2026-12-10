mod device;
mod presentation;
mod surfaces;

#[cfg(not(target_os = "linux"))]
pub(in crate::osr::host) use device::GpuReconnect;
pub(in crate::osr::host) use surfaces::Overlays;
