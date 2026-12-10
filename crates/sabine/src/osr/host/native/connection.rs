use std::time::Instant;

use winit::event_loop::ActiveEventLoop;

use super::OsrNativeHost;
#[cfg(target_os = "linux")]
use crate::bridge::CLOSING_LINE;
use crate::osr::host::types::CLOSE_GRACE;

impl OsrNativeHost {
    pub(in crate::osr::host) fn begin_close(&mut self, event_loop: &dyn ActiveEventLoop) {
        if self.closing_deadline.is_some() {
            return;
        }
        #[cfg(target_os = "linux")]
        self.emit_parent_line(CLOSING_LINE);
        self.unmap_window();
        self.send_control("close\n");
        self.closing_deadline = Some(Instant::now() + CLOSE_GRACE);
        if self.browser_gone() {
            self.force_close(event_loop);
        }
    }

    pub(in crate::osr::host) fn force_close(&mut self, _event_loop: &dyn ActiveEventLoop) {
        self.mark_closed();
    }

    pub(in crate::osr::host) fn mark_closed(&mut self) {
        self.unmap_window();
        self.drop_connection();
        #[cfg(not(target_os = "linux"))]
        {
            self.parked_renderer = None;
        }
        self.closed = true;
    }

    pub(in crate::osr::host) fn drop_connection(&mut self) {
        if let Some(socket) = self.socket.take() {
            let _ = socket.shutdown(std::net::Shutdown::Both);
        }
        self.socket_reader = None;
        self.relay.connect(None);
        self.control_writer = None;
        self.pending_messages = None;
        #[cfg(target_os = "macos")]
        {
            self.surface_broker = None;
        }
        #[cfg(windows)]
        self.reset_windows_direct();
    }
}
