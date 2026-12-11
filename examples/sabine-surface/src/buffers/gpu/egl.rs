use std::{
    ffi::{c_char, c_int, c_void},
    io,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    ptr::null_mut,
};

use libloading::Library;
use sabine::Damage;

use super::gbm::Bo;
use super::symbol;

type Display = *mut c_void;
type Handle = *mut c_void;

const EGL_PLATFORM_GBM_KHR: u32 = 0x31d7;
const EGL_OPENGL_ES_API: u32 = 0x30a0;
const EGL_CONTEXT_MAJOR_VERSION: c_int = 0x3098;
const EGL_NONE: c_int = 0x3038;
const EGL_WIDTH: c_int = 0x3057;
const EGL_HEIGHT: c_int = 0x3056;
const EGL_LINUX_DMA_BUF_EXT: u32 = 0x3270;
const EGL_LINUX_DRM_FOURCC_EXT: c_int = 0x3271;
const EGL_DMA_BUF_PLANE0_FD_EXT: c_int = 0x3272;
const EGL_DMA_BUF_PLANE0_OFFSET_EXT: c_int = 0x3273;
const EGL_DMA_BUF_PLANE0_PITCH_EXT: c_int = 0x3274;
const EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT: c_int = 0x3443;
const EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT: c_int = 0x3444;
const EGL_SYNC_NATIVE_FENCE_ANDROID: u32 = 0x3144;
const GL_FRAMEBUFFER: u32 = 0x8d40;
const GL_RENDERBUFFER: u32 = 0x8d41;
const GL_COLOR_ATTACHMENT0: u32 = 0x8ce0;
const GL_SCISSOR_TEST: u32 = 0x0c11;
const GL_COLOR_BUFFER_BIT: u32 = 0x4000;

#[derive(Clone, Copy)]
struct Functions {
    get_platform_display: unsafe extern "C" fn(u32, *mut c_void, *const isize) -> Display,
    initialize: unsafe extern "C" fn(Display, *mut c_int, *mut c_int) -> u32,
    bind_api: unsafe extern "C" fn(u32) -> u32,
    create_context: unsafe extern "C" fn(Display, Handle, Handle, *const c_int) -> Handle,
    make_current: unsafe extern "C" fn(Display, Handle, Handle, Handle) -> u32,
    destroy_context: unsafe extern "C" fn(Display, Handle) -> u32,
    terminate: unsafe extern "C" fn(Display) -> u32,
    create_image: unsafe extern "C" fn(Display, Handle, u32, Handle, *const c_int) -> Handle,
    destroy_image: unsafe extern "C" fn(Display, Handle) -> u32,
    create_sync: unsafe extern "C" fn(Display, u32, *const c_int) -> Handle,
    destroy_sync: unsafe extern "C" fn(Display, Handle) -> u32,
    dup_fence_fd: unsafe extern "C" fn(Display, Handle) -> c_int,
    image_renderbuffer: unsafe extern "C" fn(u32, Handle),
    gen_framebuffers: unsafe extern "C" fn(c_int, *mut u32),
    gen_renderbuffers: unsafe extern "C" fn(c_int, *mut u32),
    delete_framebuffers: unsafe extern "C" fn(c_int, *const u32),
    delete_renderbuffers: unsafe extern "C" fn(c_int, *const u32),
    bind_framebuffer: unsafe extern "C" fn(u32, u32),
    bind_renderbuffer: unsafe extern "C" fn(u32, u32),
    framebuffer_renderbuffer: unsafe extern "C" fn(u32, u32, u32, u32),
    enable: unsafe extern "C" fn(u32),
    scissor: unsafe extern "C" fn(c_int, c_int, c_int, c_int),
    clear_color: unsafe extern "C" fn(f32, f32, f32, f32),
    clear: unsafe extern "C" fn(u32),
    flush: unsafe extern "C" fn(),
    finish: unsafe extern "C" fn(),
}

/// A surfaceless OpenGL ES context on the GBM device, drawing into
/// dma-bufs through framebuffers.
pub(crate) struct Egl {
    display: Display,
    context: Handle,
    gl: Functions,
    _libraries: [Library; 2],
}

/// A buffer the context draws into.
pub(crate) struct Target {
    image: Handle,
    framebuffer: u32,
    renderbuffer: u32,
}

impl Egl {
    pub(crate) fn open(device: *mut c_void) -> io::Result<Self> {
        let egl = unsafe { Library::new("libEGL.so.1") }.map_err(io::Error::other)?;
        let gles = unsafe { Library::new("libGLESv2.so.2") }.map_err(io::Error::other)?;
        let proc_address = symbol::<ProcAddress>(&egl, b"eglGetProcAddress")?;
        let gl = Functions {
            get_platform_display: symbol(&egl, b"eglGetPlatformDisplay")?,
            initialize: symbol(&egl, b"eglInitialize")?,
            bind_api: symbol(&egl, b"eglBindAPI")?,
            create_context: symbol(&egl, b"eglCreateContext")?,
            make_current: symbol(&egl, b"eglMakeCurrent")?,
            destroy_context: symbol(&egl, b"eglDestroyContext")?,
            terminate: symbol(&egl, b"eglTerminate")?,
            create_image: extension(proc_address, b"eglCreateImageKHR\0")?,
            destroy_image: extension(proc_address, b"eglDestroyImageKHR\0")?,
            create_sync: extension(proc_address, b"eglCreateSyncKHR\0")?,
            destroy_sync: extension(proc_address, b"eglDestroySyncKHR\0")?,
            dup_fence_fd: extension(proc_address, b"eglDupNativeFenceFDANDROID\0")?,
            image_renderbuffer: extension(
                proc_address,
                b"glEGLImageTargetRenderbufferStorageOES\0",
            )?,
            gen_framebuffers: symbol(&gles, b"glGenFramebuffers")?,
            gen_renderbuffers: symbol(&gles, b"glGenRenderbuffers")?,
            delete_framebuffers: symbol(&gles, b"glDeleteFramebuffers")?,
            delete_renderbuffers: symbol(&gles, b"glDeleteRenderbuffers")?,
            bind_framebuffer: symbol(&gles, b"glBindFramebuffer")?,
            bind_renderbuffer: symbol(&gles, b"glBindRenderbuffer")?,
            framebuffer_renderbuffer: symbol(&gles, b"glFramebufferRenderbuffer")?,
            enable: symbol(&gles, b"glEnable")?,
            scissor: symbol(&gles, b"glScissor")?,
            clear_color: symbol(&gles, b"glClearColor")?,
            clear: symbol(&gles, b"glClear")?,
            flush: symbol(&gles, b"glFlush")?,
            finish: symbol(&gles, b"glFinish")?,
        };
        let display =
            unsafe { (gl.get_platform_display)(EGL_PLATFORM_GBM_KHR, device, null_mut()) };
        if display.is_null()
            || unsafe { (gl.initialize)(display, null_mut(), null_mut()) } == 0
            || unsafe { (gl.bind_api)(EGL_OPENGL_ES_API) } == 0
        {
            return Err(io::Error::other("EGL could not open the GPU"));
        }
        let attributes = [EGL_CONTEXT_MAJOR_VERSION, 2, EGL_NONE];
        let context =
            unsafe { (gl.create_context)(display, null_mut(), null_mut(), attributes.as_ptr()) };
        if context.is_null()
            || unsafe { (gl.make_current)(display, null_mut(), null_mut(), context) } == 0
        {
            unsafe { (gl.terminate)(display) };
            return Err(io::Error::other("EGL could not make a surfaceless context"));
        }
        Ok(Self {
            display,
            context,
            gl,
            _libraries: [egl, gles],
        })
    }

    pub(crate) fn target(&self, bo: &Bo, format: u32) -> io::Result<Target> {
        let attributes = [
            EGL_WIDTH,
            bo.width as c_int,
            EGL_HEIGHT,
            bo.height as c_int,
            EGL_LINUX_DRM_FOURCC_EXT,
            format as c_int,
            EGL_DMA_BUF_PLANE0_FD_EXT,
            bo.fd.as_raw_fd(),
            EGL_DMA_BUF_PLANE0_OFFSET_EXT,
            0,
            EGL_DMA_BUF_PLANE0_PITCH_EXT,
            bo.stride as c_int,
            EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT,
            bo.modifier as u32 as c_int,
            EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT,
            (bo.modifier >> 32) as u32 as c_int,
            EGL_NONE,
        ];
        let gl = &self.gl;
        let image = unsafe {
            (gl.create_image)(
                self.display,
                null_mut(),
                EGL_LINUX_DMA_BUF_EXT,
                null_mut(),
                attributes.as_ptr(),
            )
        };
        if image.is_null() {
            return Err(io::Error::other("EGL could not import the buffer"));
        }
        let mut target = Target {
            image,
            framebuffer: 0,
            renderbuffer: 0,
        };
        unsafe {
            (gl.gen_renderbuffers)(1, &mut target.renderbuffer);
            (gl.bind_renderbuffer)(GL_RENDERBUFFER, target.renderbuffer);
            (gl.image_renderbuffer)(GL_RENDERBUFFER, image);
            (gl.gen_framebuffers)(1, &mut target.framebuffer);
            (gl.bind_framebuffer)(GL_FRAMEBUFFER, target.framebuffer);
            (gl.framebuffer_renderbuffer)(
                GL_FRAMEBUFFER,
                GL_COLOR_ATTACHMENT0,
                GL_RENDERBUFFER,
                target.renderbuffer,
            );
            (gl.enable)(GL_SCISSOR_TEST);
        }
        Ok(target)
    }

    /// Fills each rectangle with its color. Row 0 of a framebuffer is the
    /// buffer's first row, the top of the picture on the desktop.
    pub(crate) fn fill(&self, target: &Target, rects: &[(Damage, [f32; 3])]) {
        let gl = &self.gl;
        unsafe {
            (gl.bind_framebuffer)(GL_FRAMEBUFFER, target.framebuffer);
            for (rect, [red, green, blue]) in rects {
                (gl.scissor)(rect.x, rect.y, rect.width, rect.height);
                (gl.clear_color)(*red, *green, *blue, 1.0);
                (gl.clear)(GL_COLOR_BUFFER_BIT);
            }
        }
    }

    /// A sync file that signals once everything drawn so far is done.
    pub(crate) fn fence(&self) -> io::Result<OwnedFd> {
        let gl = &self.gl;
        let attributes = [EGL_NONE];
        let sync = unsafe {
            (gl.create_sync)(
                self.display,
                EGL_SYNC_NATIVE_FENCE_ANDROID,
                attributes.as_ptr(),
            )
        };
        if sync.is_null() {
            return Err(io::Error::other("EGL could not make a fence"));
        }
        unsafe { (gl.flush)() };
        let fd = unsafe { (gl.dup_fence_fd)(self.display, sync) };
        unsafe { (gl.destroy_sync)(self.display, sync) };
        if fd < 0 {
            return Err(io::Error::other("EGL could not export the fence"));
        }
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }

    /// Waits until everything drawn so far is done, for desktops without
    /// explicit sync.
    pub(crate) fn finish(&self) {
        unsafe { (self.gl.finish)() };
    }

    pub(crate) fn free(&self, target: Target) {
        let gl = &self.gl;
        unsafe {
            (gl.delete_framebuffers)(1, &target.framebuffer);
            (gl.delete_renderbuffers)(1, &target.renderbuffer);
            (gl.destroy_image)(self.display, target.image);
        }
    }
}

type ProcAddress = unsafe extern "C" fn(*const c_char) -> *mut c_void;

fn extension<T: Copy>(proc_address: ProcAddress, name: &[u8]) -> io::Result<T> {
    let address = unsafe { proc_address(name.as_ptr().cast()) };
    if address.is_null() {
        let name = String::from_utf8_lossy(&name[..name.len() - 1]);
        return Err(io::Error::other(format!("the GPU driver lacks {name}")));
    }
    Ok(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&address) })
}

impl Drop for Egl {
    fn drop(&mut self) {
        let gl = &self.gl;
        unsafe {
            (gl.make_current)(self.display, null_mut(), null_mut(), null_mut());
            (gl.destroy_context)(self.display, self.context);
            (gl.terminate)(self.display);
        }
    }
}
