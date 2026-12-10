// ☢️ WARNING: RADIOACTIVE WINDOWS SLOP BELOW ☢️
//
// The browser host duplicates each DirectComposition surface's NT handle into
// this process once. Adopting it into `SharedHandle` ensures it is closed
// cleanly once imported or discarded.

use windows::Win32::Foundation::{CloseHandle, HANDLE};

#[derive(Debug)]
pub(crate) struct SharedHandle(HANDLE);

// Safety: an NT handle is a process-wide kernel object reference.
unsafe impl Send for SharedHandle {}
unsafe impl Sync for SharedHandle {}

impl SharedHandle {
    /// Takes ownership of a handle the browser host opened in this process.
    pub(crate) fn adopt(value: u64) -> Self {
        Self(HANDLE(value as *mut std::ffi::c_void))
    }

    pub(crate) fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for SharedHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
