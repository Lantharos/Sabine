#[cfg(windows)]
use std::{cell::RefCell, collections::VecDeque, rc::Rc};

use sabine_platform::ShortcutInhibitor;
#[cfg(windows)]
use sabine_platform::SystemKey;
use serde_json::Value;

use crate::osr::host::native::OsrNativeHost;
use crate::osr::host::page::BridgeRequest;

#[derive(Default)]
pub(in crate::osr::host) struct ShortcutInhibition {
    requested: bool,
    surface: bool,
    inhibitor: Option<ShortcutInhibitor>,
    #[cfg(windows)]
    system_keys: Rc<RefCell<VecDeque<SystemKey>>>,
}

impl OsrNativeHost {
    pub(in crate::osr::host) fn answer_inhibit_shortcuts(&mut self, request: &BridgeRequest) {
        let enabled = serde_json::from_str::<Value>(request.payload)
            .ok()
            .and_then(|params| params.get("enabled")?.as_bool());
        let result = match enabled {
            Some(enabled) => self.set_shortcuts_inhibited(enabled),
            None => Err("inhibitShortcuts expects a boolean".to_string()),
        };
        self.send_bridge_response(
            request.browser_id,
            request.request_id,
            result.map(|()| Value::Null),
        );
    }

    fn set_shortcuts_inhibited(&mut self, enabled: bool) -> Result<(), String> {
        self.shortcuts.requested = enabled;
        self.reconcile_shortcut_inhibitor()
    }

    /// Inhibits the desktop's shortcuts while a native surface that asks for
    /// it has the keys, whatever the page asked for the whole window.
    #[cfg(target_os = "linux")]
    pub(in crate::osr::host) fn inhibit_surface_shortcuts(
        &mut self,
        enabled: bool,
    ) -> Result<(), String> {
        self.shortcuts.surface = enabled;
        let result = self.reconcile_shortcut_inhibitor();
        if result.is_err() {
            self.shortcuts.surface = false;
        }
        result
    }

    fn reconcile_shortcut_inhibitor(&mut self) -> Result<(), String> {
        if !self.shortcuts.requested && !self.shortcuts.surface {
            self.shortcuts.inhibitor = None;
            return Ok(());
        }
        self.restore_shortcut_inhibitor()
    }

    pub(in crate::osr::host) fn restore_shortcut_inhibitor(&mut self) -> Result<(), String> {
        let wanted = self.shortcuts.requested || self.shortcuts.surface;
        if !wanted || self.shortcuts.inhibitor.is_some() {
            return Ok(());
        }
        let Some(window) = self.window.clone() else {
            return Ok(());
        };
        #[cfg(not(target_os = "windows"))]
        let inhibitor = ShortcutInhibitor::new(window.as_ref());
        #[cfg(windows)]
        let inhibitor = {
            let system_keys = Rc::clone(&self.shortcuts.system_keys);
            let proxy = self.proxy.clone();
            ShortcutInhibitor::new(window.as_ref(), move |key| {
                system_keys.borrow_mut().push_back(key);
                proxy.wake_up();
            })
        };
        match inhibitor {
            Ok(inhibitor) => {
                self.shortcuts.inhibitor = Some(inhibitor);
                Ok(())
            }
            Err(error) => {
                self.shortcuts.requested = false;
                Err(error)
            }
        }
    }

    pub(in crate::osr::host) fn release_shortcut_inhibitor(&mut self) {
        self.shortcuts.inhibitor = None;
    }

    #[cfg(windows)]
    pub(in crate::osr::host) fn forward_system_keys(&self) {
        let keys = std::mem::take(&mut *self.shortcuts.system_keys.borrow_mut());
        for key in keys {
            self.send_system_key(key);
        }
    }
}
