use std::{cell::Cell, rc::Rc};

use sabine_platform::CloakWatch;
use sabine_platform::shell::Window;

use crate::osr::host::native::OsrNativeHost;

/// Whether DWM hides the window, as it does on another virtual desktop,
/// which keeps it out of sight like minimizing does.
#[derive(Default)]
pub(in crate::osr::host) struct Cloaking {
    watch: Option<CloakWatch>,
    cloaked: Rc<Cell<bool>>,
    applied: bool,
}

impl Cloaking {
    pub(in crate::osr::host) fn cloaked(&self) -> bool {
        self.applied
    }
}

impl OsrNativeHost {
    pub(in crate::osr::host) fn watch_cloaking(&mut self, window: &Window) {
        let cloaked = Rc::clone(&self.cloaking.cloaked);
        let proxy = self.proxy.clone();
        let watch = CloakWatch::new(window, move |now| {
            cloaked.set(now);
            proxy.wake_up();
        });
        self.cloaking.watch = watch
            .inspect_err(|error| sabine_runtime::report_error("window", error.clone()))
            .ok();
    }

    pub(in crate::osr::host) fn forget_cloaking(&mut self) {
        self.cloaking = Cloaking::default();
    }

    pub(in crate::osr::host) fn sync_cloaking(&mut self) {
        let cloaked = self.cloaking.cloaked.get();
        if cloaked == self.cloaking.applied {
            return;
        }
        self.cloaking.applied = cloaked;
        let minimized = self
            .window
            .as_ref()
            .is_some_and(|window| window.is_minimized() == Some(true));
        self.set_occluded(cloaked || minimized);
    }
}
