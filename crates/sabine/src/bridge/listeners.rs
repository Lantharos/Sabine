use std::{
    panic::AssertUnwindSafe,
    sync::{Arc, LazyLock},
    thread,
};

use super::emitter::BridgeEventEmitter;
use crate::WindowId;
use crate::window::{CLOSE_REQUESTED_LINE, WindowListeners};

type Job = Box<dyn FnOnce() + Send>;

/// Hands what a window reports to the app's listeners, which run in the
/// order windows report on a thread of their own, so a listener that takes
/// its time never holds up a window's bridge. A window someone asked to
/// close closes once its listener allows it, and the window hears the app's
/// answers to its pages' permission requests and downloads.
#[derive(Clone)]
pub(super) struct WindowReports {
    window: WindowId,
    listeners: Arc<WindowListeners>,
    emitter: BridgeEventEmitter,
}

impl WindowReports {
    pub(super) fn new(
        window: WindowId,
        listeners: Arc<WindowListeners>,
        emitter: BridgeEventEmitter,
    ) -> Self {
        Self {
            window,
            listeners,
            emitter,
        }
    }

    pub(super) fn report(&self, line: String) {
        let reports = self.clone();
        run_in_order(move || {
            if line == CLOSE_REQUESTED_LINE {
                if reports.listeners.allows_close(reports.window) {
                    reports.emitter.close_window(reports.window);
                }
            } else if let Some((command, answer)) = reports.listeners.answer(reports.window, &line)
            {
                reports
                    .emitter
                    .answer_window(reports.window, command, &answer);
            } else {
                reports.listeners.deliver(reports.window, &line);
            }
        });
    }

    pub(super) fn displays_changed(&self, displays: Vec<sabine_platform::Display>) {
        let reports = self.clone();
        run_in_order(move || {
            if let Some(listener) = &reports.listeners.displays {
                listener.deliver(&displays);
            }
        });
    }

    /// Reports the window closed, and returns once every listener has heard
    /// all it reported, so the app's process outlives none of them.
    pub(super) fn closed(&self) {
        let reports = self.clone();
        let (heard, all_heard) = crossbeam_channel::bounded(1);
        run_in_order(move || {
            reports.listeners.closed(reports.window);
            let _ = heard.send(());
        });
        let _ = all_heard.recv();
    }
}

/// Runs `job` on the listeners' thread after every job handed to it before.
pub(super) fn run_in_order(job: impl FnOnce() + Send + 'static) {
    static JOBS: LazyLock<crossbeam_channel::Sender<Job>> = LazyLock::new(|| {
        let (jobs, queue) = crossbeam_channel::unbounded::<Job>();
        thread::spawn(move || {
            for job in queue {
                if let Err(payload) = std::panic::catch_unwind(AssertUnwindSafe(job)) {
                    let message = payload
                        .downcast_ref::<&str>()
                        .copied()
                        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                        .unwrap_or("window listener panicked");
                    sabine_runtime::report_error("listeners", message);
                }
            }
        });
        jobs
    });
    let _ = JOBS.send(Box::new(job));
}
