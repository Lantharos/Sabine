use sabine_bridge::{BridgeBindings, BridgeHandlers};

mod builder;
pub(crate) mod config;
mod launch;
mod listeners;
mod manifest;
pub(crate) mod origins;
mod overlay;
mod placement;
#[cfg(target_os = "linux")]
pub(crate) mod restore;
pub(crate) mod style;

pub use builder::AppChrome;
use config::SabineWindowConfig;
pub use config::{
    DocumentTypes, SabineLifecyclePolicy, SabineWindowChrome, SabineWindowControlAction,
    SabineWindowControlRegion, Spellcheck,
};
pub(crate) use listeners::{
    AppearanceListener, CLOSE_REQUESTED_LINE, CloseRequestListener, ClosedListener, DISPLAYS_LINE,
    DesktopEventListener, DisplaysListener, LaunchListener, MenuItemListener, PAGE_LOST_LINE,
    PAGE_STARTED_LINE, PERMISSION_REQUEST_LINE, PermissionListener, QuitListener, VISIBILITY_LINE,
    VisibilityListener, WindowListeners, appearance_line, menu_item_line,
};
pub use listeners::{
    Download, DownloadControl, DownloadDecision, DownloadState, PermissionDecision,
    PermissionRequest, WindowVisibility,
};
pub use manifest::resource_path;
pub use overlay::{SabineOverlay, SabineOverlayAnchor, overlays_supported};
#[cfg(not(target_os = "windows"))]
pub(crate) use placement::launch_scale_factor;
#[cfg(not(target_os = "linux"))]
pub(crate) use placement::overlay_position;
pub(crate) use placement::{centered_window_position, remembered_size, screen_share_size};
pub use style::Color as SabineColor;

use crate::launch::bootstrap::Reopen;
use crate::{error::SabineResult, host::SabineProcess};

/// Cross-platform Sabine window builder.
#[derive(Clone, Debug)]
pub struct SabineWindow {
    pub(crate) config: SabineWindowConfig,
    bridge_handlers: BridgeHandlers,
    bridge_bindings: BridgeBindings,
}

impl SabineWindow {
    /// Runs child host modes when needed, builds the window, then launches it.
    ///
    /// Typical app entry:
    /// ```ignore
    /// fn main() {
    ///     SabineWindow::main(|window| {
    ///         Ok(window.app().title("My App"))
    ///     });
    /// }
    /// ```
    pub fn main(build: impl FnOnce(Self) -> SabineResult<Self>) -> ! {
        Self::main_with_process(build, |_| {})
    }

    /// Runs a Sabine app and exposes the launched process before waiting.
    ///
    /// Use this when application state needs the process event emitter or
    /// launch metrics for the lifetime of the window.
    pub fn main_with_process(
        build: impl FnOnce(Self) -> SabineResult<Self>,
        launched: impl FnOnce(&SabineProcess),
    ) -> ! {
        Self::main_with_process_mut(build, |process| launched(process))
    }

    /// Runs a Sabine app and allows opening same-process windows before the
    /// process enters its wait loop.
    pub fn main_with_process_mut(
        build: impl FnOnce(Self) -> SabineResult<Self>,
        launched: impl FnOnce(&mut SabineProcess),
    ) -> ! {
        let args = std::env::args_os().collect::<Vec<_>>();
        if crate::dispatch_host_mode_from_args(&args) {
            std::process::exit(0);
        }
        let window = match Self::new().with_framework_config().and_then(build) {
            Ok(window) => window,
            Err(error) => {
                if crate::launch::bootstrap::installer::requested(&args) {
                    sabine_runtime::report_error("installer", &error);
                    println!("Could not configure the application: {error}");
                    std::process::exit(1);
                }
                crate::launch::bootstrap::show_failure(
                    "The app couldn't start",
                    &error,
                    Reopen::Never,
                );
                std::process::exit(1);
            }
        };
        let name = window.config.title.clone();
        match window.launch() {
            Ok(mut process) => {
                launched(&mut process);
                match process.wait() {
                    Ok(status) => std::process::exit(status.code().unwrap_or(1)),
                    Err(error) => {
                        crate::launch::bootstrap::show_failure(
                            &format!("{name} stopped unexpectedly"),
                            &error,
                            Reopen::Offer,
                        );
                        std::process::exit(1);
                    }
                }
            }
            Err(
                crate::SabineError::InstanceAlreadyRunning | crate::SabineError::SetupCancelled,
            ) => std::process::exit(0),
            Err(crate::SabineError::SetupFailed) => std::process::exit(1),
            Err(error) => {
                crate::launch::bootstrap::show_failure(
                    &format!("{name} couldn't open"),
                    &error,
                    Reopen::Offer,
                );
                std::process::exit(1);
            }
        }
    }

    /// Conventional desktop app: system chrome, opaque, browser-tab lifecycle.
    pub fn app(self) -> Self {
        self.system_chrome()
            .transparent(false)
            .lifecycle_policy(SabineLifecyclePolicy::browser_tab())
    }

    /// Frameless glass palette/launcher with hide-on-blur and palette lifecycle.
    pub fn palette(self) -> Self {
        self.frameless()
            .glass()
            .hide_on_blur(true)
            .skip_taskbar(true)
            .lifecycle_policy(SabineLifecyclePolicy::hidden_window())
    }

    /// Warm background/tray host: starts hidden with palette lifecycle.
    /// Pair with [`Self::tray_icon`] and
    /// [`Self::single_instance`]`(SingleInstancePolicy::FocusExisting)`.
    pub fn tray_app(self) -> Self {
        self.hidden()
            .skip_taskbar(true)
            .lifecycle_policy(SabineLifecyclePolicy::hidden_window())
    }

    /// Background app: launches without its window, so no window host or
    /// browser runs until the app is activated or
    /// [`SabineProcessHandle::present`](crate::SabineProcessHandle::present)
    /// is called. Closing the window ends its host and browser while the app
    /// keeps running, until the next activation opens the window again.
    pub fn background(mut self) -> Self {
        self.config.background = true;
        self
    }

    pub fn new() -> Self {
        Self {
            config: SabineWindowConfig::default(),
            bridge_handlers: BridgeHandlers::default(),
            bridge_bindings: BridgeBindings::default(),
        }
    }
}

impl Default for SabineWindow {
    fn default() -> Self {
        Self::new()
    }
}
