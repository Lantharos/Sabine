use std::{
    ffi::{c_int, c_void},
    fs::File,
    io,
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
    ptr::NonNull,
};

use libloading::Library;

use super::symbol;

const RENDER_NODE: &str = "/dev/dri/renderD128";

type CreateDevice = unsafe extern "C" fn(c_int) -> *mut c_void;
type DestroyDevice = unsafe extern "C" fn(*mut c_void);
type CreateBo =
    unsafe extern "C" fn(*mut c_void, u32, u32, u32, *const u64, u32, u32) -> *mut c_void;
type BoU32 = unsafe extern "C" fn(*mut c_void) -> u32;
type BoU64 = unsafe extern "C" fn(*mut c_void) -> u64;
type BoInt = unsafe extern "C" fn(*mut c_void) -> c_int;
type BoDestroy = unsafe extern "C" fn(*mut c_void);

#[derive(Clone, Copy)]
struct Functions {
    create_bo: CreateBo,
    stride: BoU32,
    modifier: BoU64,
    planes: BoInt,
    fd: BoInt,
    destroy_bo: BoDestroy,
    destroy_device: DestroyDevice,
}

/// A GBM device on the first render node, loaded at run time.
pub(crate) struct Gbm {
    device: NonNull<c_void>,
    gbm: Functions,
    node: File,
    _library: Library,
}

/// A single-plane dma-buf the GPU renders into.
pub(crate) struct Bo {
    bo: NonNull<c_void>,
    pub(crate) fd: OwnedFd,
    pub(crate) stride: u32,
    pub(crate) modifier: u64,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

impl Gbm {
    pub(crate) fn open() -> io::Result<Self> {
        let library = unsafe { Library::new("libgbm.so.1") }.map_err(io::Error::other)?;
        let node = File::options().read(true).write(true).open(RENDER_NODE)?;
        let create_device = symbol::<CreateDevice>(&library, b"gbm_create_device")?;
        let gbm = Functions {
            create_bo: symbol(&library, b"gbm_bo_create_with_modifiers2")?,
            stride: symbol(&library, b"gbm_bo_get_stride")?,
            modifier: symbol(&library, b"gbm_bo_get_modifier")?,
            planes: symbol(&library, b"gbm_bo_get_plane_count")?,
            fd: symbol(&library, b"gbm_bo_get_fd")?,
            destroy_bo: symbol(&library, b"gbm_bo_destroy")?,
            destroy_device: symbol(&library, b"gbm_device_destroy")?,
        };
        let device = NonNull::new(unsafe { create_device(node.as_raw_fd()) })
            .ok_or_else(|| io::Error::other("GBM could not open the render node"))?;
        Ok(Self {
            device,
            gbm,
            node,
            _library: library,
        })
    }

    pub(crate) fn device(&self) -> *mut c_void {
        self.device.as_ptr()
    }

    pub(crate) fn node(&self) -> BorrowedFd<'_> {
        self.node.as_fd()
    }

    /// Allocates a buffer in one of `modifiers`, the layouts the desktop takes.
    pub(crate) fn allocate(
        &self,
        format: u32,
        modifiers: &[u64],
        width: u32,
        height: u32,
    ) -> io::Result<Bo> {
        let bo = unsafe {
            (self.gbm.create_bo)(
                self.device.as_ptr(),
                width,
                height,
                format,
                modifiers.as_ptr(),
                modifiers.len() as u32,
                0,
            )
        };
        let bo = NonNull::new(bo).ok_or_else(|| io::Error::other("GBM could not allocate"))?;
        let fd = unsafe { (self.gbm.fd)(bo.as_ptr()) };
        if fd < 0 || unsafe { (self.gbm.planes)(bo.as_ptr()) } != 1 {
            unsafe { (self.gbm.destroy_bo)(bo.as_ptr()) };
            return Err(io::Error::other(
                "GBM made a buffer this example can't share",
            ));
        }
        Ok(Bo {
            bo,
            fd: unsafe { OwnedFd::from_raw_fd(fd) },
            stride: unsafe { (self.gbm.stride)(bo.as_ptr()) },
            modifier: unsafe { (self.gbm.modifier)(bo.as_ptr()) },
            width,
            height,
        })
    }

    pub(crate) fn free(&self, bo: Bo) {
        unsafe { (self.gbm.destroy_bo)(bo.bo.as_ptr()) };
    }
}

impl Drop for Gbm {
    fn drop(&mut self) {
        unsafe { (self.gbm.destroy_device)(self.device.as_ptr()) };
    }
}
