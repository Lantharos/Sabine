use sabine_platform::shell::Window;

use crate::osr::host::native::OsrNativeHost;

/// Whether the desktop maximized, fullscreened or tiled the window. Windows
/// in any of these states sit against screen edges, so their corners are
/// square.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::osr::host) struct ToplevelState {
    maximized: bool,
    fullscreen: bool,
    tiled: bool,
}

impl ToplevelState {
    pub(in crate::osr::host) fn floating(self) -> bool {
        !(self.maximized || self.fullscreen || self.tiled)
    }

    pub(in crate::osr::host) fn fullscreen(self) -> bool {
        self.fullscreen
    }
}

impl OsrNativeHost {
    fn read_toplevel_state(&self) -> ToplevelState {
        let Some(window) = &self.window else {
            return ToplevelState::default();
        };
        ToplevelState {
            maximized: window.is_maximized(),
            fullscreen: window.is_fullscreen(),
            tiled: is_tiled(window),
        }
    }

    /// Follows the state the desktop configured the window with, squaring the
    /// window's regions while it is not floating.
    pub(in crate::osr::host) fn sync_toplevel_state(&mut self) {
        let state = self.read_toplevel_state();
        if state == self.toplevel {
            return;
        }
        if state.floating() != self.toplevel.floating() {
            self.effect_regions_dirty = true;
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
        self.toplevel = state;
        self.send_toplevel_state();
    }

    pub(in crate::osr::host) fn send_toplevel_state(&self) {
        let ToplevelState {
            maximized,
            fullscreen,
            tiled,
        } = self.toplevel;
        self.send_control(format!(
            "toplevel\t{}\t{}\t{}\n",
            u8::from(maximized),
            u8::from(fullscreen),
            u8::from(tiled)
        ));
    }
}

#[cfg(target_os = "linux")]
fn is_tiled(window: &Window) -> bool {
    window.is_tiled()
}

#[cfg(not(target_os = "linux"))]
fn is_tiled(_window: &Window) -> bool {
    false
}
