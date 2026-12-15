use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use sabine_platform::Display;
use sabine_platform::shell::ActiveEventLoop;

use super::BridgeRequest;
use crate::osr::host::native::OsrNativeHost;
use crate::window::DISPLAYS_LINE;

/// The displays connected to the computer, read again whenever the shared
/// host watcher bumps its generation counter.
pub(in crate::osr::host) struct Displays {
    current: Vec<Display>,
    seen_generation: u64,
    generation: Arc<AtomicU64>,
}

impl Displays {
    pub(in crate::osr::host) fn new(generation: Arc<AtomicU64>) -> Self {
        Self {
            current: Vec::new(),
            seen_generation: 0,
            generation,
        }
    }
}

impl OsrNativeHost {
    /// Reads the displays again once the desktop said they changed, and tells
    /// the page and the app when they did.
    pub(in crate::osr::host) fn refresh_displays(&mut self, event_loop: &ActiveEventLoop) {
        let generation = self.displays.generation.load(Ordering::Acquire);
        if self.displays.seen_generation == generation {
            return;
        }
        self.displays.seen_generation = generation;
        let displays = sabine_platform::displays(event_loop);
        if displays == self.displays.current {
            return;
        }
        self.displays.current = displays;
        let json = serde_json::json!(self.displays.current);
        self.send_control(format!(
            "SABINE_BRIDGE_EVENT\t\"{}\"\t{json}\n",
            sabine_bridge::DISPLAYS_EVENT
        ));
        self.emit_parent_line(&format!("{DISPLAYS_LINE}\t{json}"));
    }

    pub(super) fn answer_displays(&self, request: &BridgeRequest) {
        self.send_bridge_response(
            request.browser_id,
            request.request_id,
            Ok(serde_json::json!(self.displays.current)),
        );
    }
}
