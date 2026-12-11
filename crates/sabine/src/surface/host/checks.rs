//! Checks on what an app sends before it reaches the compositor, which ends
//! the whole window's connection over a buffer it cannot use.

use std::os::fd::{AsRawFd, OwnedFd};

use wayland_client::protocol::wl_shm;

use super::present::Presenter;
use crate::surface::types::DmabufFormat;
use crate::surface::wire::Plane;

const DRM_FORMAT_ARGB8888: u32 = u32::from_le_bytes(*b"AR24");
const DRM_FORMAT_XRGB8888: u32 = u32::from_le_bytes(*b"XR24");
const MAX_PLANES: usize = 4;

pub(super) fn dmabuf(
    presenter: &Presenter,
    width: u32,
    height: u32,
    format: DmabufFormat,
    planes: &[Plane],
    fds: &[OwnedFd],
) -> Result<(), String> {
    if !presenter.formats.contains(&format) {
        return Err(format!(
            "the desktop cannot show format {:#x} with modifier {:#x}",
            format.format, format.modifier
        ));
    }
    dimensions(width, height)?;
    if planes.is_empty() || planes.len() > MAX_PLANES || planes.len() != fds.len() {
        return Err("a dma-buf needs one descriptor per plane, at most four".into());
    }
    for (index, (plane, fd)) in planes.iter().zip(fds).enumerate() {
        let rows = if index == 0 { u64::from(height) } else { 1 };
        let end = u64::from(plane.offset) + u64::from(plane.stride) * rows;
        if plane.stride == 0 || end > file_size(fd) {
            return Err(format!("plane {index} of the dma-buf reaches past its end"));
        }
    }
    Ok(())
}

/// The size of the pool a shared-memory buffer needs.
pub(super) fn shm(
    presenter: &Presenter,
    offset: u32,
    width: u32,
    height: u32,
    stride: u32,
    format: u32,
    fds: &[OwnedFd],
) -> Result<i32, String> {
    dimensions(width, height)?;
    let [fd] = fds else {
        return Err("shared memory needs one descriptor".into());
    };
    let bytes = bytes_per_pixel(format)
        .filter(|_| presenter.shm_formats.contains(&(shm_format(format) as u32)))
        .ok_or_else(|| format!("the desktop cannot show shared memory in format {format:#x}"))?;
    if u64::from(stride) < u64::from(width) * bytes {
        return Err("the stride is shorter than a row".into());
    }
    let end = u64::from(offset) + u64::from(stride) * u64::from(height);
    if end > file_size(fd) {
        return Err("the buffer reaches past the end of its memory".into());
    }
    i32::try_from(end).map_err(|_| "the buffer is too large".into())
}

/// A timeline must be a DRM syncobj, or the compositor ends the connection.
pub(super) fn syncobj(fds: &[OwnedFd]) -> Result<(), String> {
    let [fd] = fds else {
        return Err("a timeline needs one descriptor".into());
    };
    let target = std::fs::read_link(format!("/proc/self/fd/{}", fd.as_raw_fd()));
    match target {
        Ok(target) if target.as_os_str() == "anon_inode:syncobj_file" => Ok(()),
        _ => Err("the timeline is not a DRM syncobj".into()),
    }
}

/// `wl_shm` names formats by DRM fourcc, except its two original ones.
pub(super) fn shm_format(fourcc: u32) -> wl_shm::Format {
    let code = match fourcc {
        DRM_FORMAT_ARGB8888 => 0,
        DRM_FORMAT_XRGB8888 => 1,
        other => other,
    };
    wl_shm::Format::try_from(code).expect("a format wl_shm names")
}

fn bytes_per_pixel(fourcc: u32) -> Option<u64> {
    match &fourcc.to_le_bytes() {
        b"AR24" | b"XR24" | b"AB24" | b"XB24" | b"RA24" | b"RX24" | b"BA24" | b"BX24" | b"AR30"
        | b"XR30" | b"AB30" | b"XB30" => Some(4),
        b"RG16" | b"BG16" => Some(2),
        b"AB4H" | b"XB4H" => Some(8),
        _ => None,
    }
}

fn dimensions(width: u32, height: u32) -> Result<(), String> {
    let fits = |value: u32| (1..=i32::MAX as u32).contains(&value);
    if fits(width) && fits(height) {
        Ok(())
    } else {
        Err("the buffer has no size".into())
    }
}

fn file_size(fd: &OwnedFd) -> u64 {
    let mut stat = unsafe { std::mem::zeroed::<libc::stat>() };
    if unsafe { libc::fstat(fd.as_raw_fd(), &mut stat) } != 0 {
        return 0;
    }
    u64::try_from(stat.st_size).unwrap_or(0)
}
