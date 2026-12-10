use std::time::Instant;

use winit::event_loop::ActiveEventLoop;

use crate::osr::host::native::OsrNativeHost;

impl OsrNativeHost {
    /// Runs whatever is due, and returns the soonest deadline still waiting.
    pub(in crate::osr::host) fn drive_deadlines(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
    ) -> Option<Instant> {
        self.next_deadline(event_loop)
    }

    fn next_deadline(&mut self, event_loop: &dyn ActiveEventLoop) -> Option<Instant> {
        if let Some(deadline) = self.closing_deadline {
            if Instant::now() < deadline {
                return Some(deadline);
            }
            self.force_close(event_loop);
            return None;
        }
        let connection = [
            self.drive_recovery(),
            self.drive_handoff(),
            self.drive_incompatible_browser(),
        ];
        if self.failure.is_some() {
            self.force_close(event_loop);
            return None;
        }
        #[cfg(not(target_os = "linux"))]
        let gpu_reconnect = self.gpu_reconnect_deadline();
        #[cfg(target_os = "linux")]
        let gpu_reconnect = None;
        connection
            .into_iter()
            .chain([
                self.drive_pending_suspend(),
                self.drive_loading(),
                self.drive_tooltip(),
                self.watch_first_frame(),
                self.watch_reveal_hold(),
                self.drive_resize_paint(),
                self.drive_freeze(),
                gpu_reconnect,
            ])
            .flatten()
            .min()
    }

    fn drive_freeze(&mut self) -> Option<Instant> {
        self.refresh_freeze();
        let deadline = self.freeze_deadline?;
        if Instant::now() < deadline {
            return Some(deadline);
        }
        self.freeze();
        None
    }
}
