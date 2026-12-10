use super::command::BridgeCommand;
use super::handlers::{BridgeHandlers, BridgeOutcome};

/// Remote origins whose documents may use the bridge. The app's own pages
/// always may.
#[derive(Clone, Debug, Default)]
pub struct ContentSecurity {
    pub remote_content: bool,
    pub allowed_origins: Vec<String>,
}

impl ContentSecurity {
    pub fn allow_origin(mut self, origin: impl Into<String>) -> Self {
        self.remote_content = true;
        let origin = origin.into();
        if !self
            .allowed_origins
            .iter()
            .any(|allowed| allowed == &origin)
        {
            self.allowed_origins.push(origin);
        }
        self
    }

    pub fn remote_content(mut self, enabled: bool) -> Self {
        self.remote_content = enabled;
        self
    }
}

#[derive(Clone, Debug)]
pub struct BridgeRuntime {
    handlers: BridgeHandlers,
}

impl BridgeRuntime {
    pub fn new(handlers: BridgeHandlers) -> Self {
        Self { handlers }
    }

    /// Dispatch from an authenticated native host after it has authorized the live document.
    /// This entry point must never receive requests directly from page-controlled transports.
    pub fn dispatch_from_authorized_document(&self, command: BridgeCommand) -> BridgeOutcome {
        self.handlers.dispatch(command)
    }
}
