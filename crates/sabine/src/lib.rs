mod bridge;
mod clipboard;
mod desktop;
mod diagnostics;
mod error;
mod host;
mod launch;
mod media;
mod menu;
mod osr;
mod render;
mod storage;
#[cfg(target_os = "linux")]
mod surface;
mod updates;
mod window;

pub use bridge::{
    ALERT_BUTTON_LIMIT, Alert, AlertAnswer, AlertButton, AlertReply, AlertRole, BridgeEventEmitter,
    DialogAnswer, DialogInput, DialogReply, MessageDialog,
};
pub use desktop::TrayHandle;
pub use diagnostics::{CrashReport, CrashReports, Logging};
pub use error::{SabineError, SabineResult};
pub use host::{SabineProcess, SabineProcessHandle, WindowId};
#[cfg(target_os = "linux")]
pub use launch::confine::documents;
pub use launch::metrics::{SabineLaunchMetric, SabineLaunchMetricsSnapshot};
pub use log;
pub use menu::{MenuActivation, MenuItem, MenuKind, MenuRole};
pub use sabine_bridge::{
    ActivityOptions, ActivityRecord, BridgeCommandDescriptor, ContentSecurity, GuestBounds,
    GuestCreateOptions, GuestDownloadAction, GuestHostControl, GuestPopupPolicy, KeepAwake,
    SabineActivityLease, WindowControl, WindowSize,
};
pub use sabine_platform::{
    BackdropMaterial, BackdropPreference, BackdropRole, Display, DisplayRect,
    WindowBackgroundEffect, WindowInsets, WindowRegion, WindowRegionRect, WindowRegions,
};
pub use sabine_runtime::{RuntimeConfig, RuntimeMode};
pub use sabine_service::{AppEnvironment, Permission};
pub use storage::{Secrets, Store, StoreChange};
#[cfg(target_os = "linux")]
pub use surface::{
    Damage, DmabufFormat, DmabufPlane, NativeSurface, ScrollDelta, SurfaceBuffer, SurfaceDmabuf,
    SurfaceEvent, SurfaceShm, SurfaceTimeline, SyncPoint,
};
pub use thermal_commands::{
    AppEvent, Bytes, CommandError, CommandRequest, CommandResponse, CommandResult, TypedRequest,
    WithBody,
};
pub use thermal_desktop::{
    AppBadge, AppProgress, Appearance, AutostartEntry, GlobalShortcutActivation,
    GlobalShortcutFailure, GlobalShortcutRegistration, IdleState, IdleWatch, NativeMessagingHost,
    Notification, NotificationAction, NotificationEvent, PlatformEvent, PowerEvent, PowerSource,
    PowerState, Shortcut, ShortcutModifiers, SingleInstanceActivation, SingleInstancePolicy,
    SleepBlocker, TrayActivation, TrayIcon, TrayMenuItem, TrayMenuItemKind, Urgency, async_runtime,
};
pub use updates::{AppUpdate, AppUpdates, UpdateProgress, UpdateState, UpdateStatus};
pub use window::{
    AppChrome, Download, DownloadControl, DownloadDecision, DownloadState, PermissionDecision,
    PermissionRequest, SabineColor, SabineLifecyclePolicy, SabineOverlay, SabineOverlayAnchor,
    SabineWindow, SabineWindowChrome, SabineWindowControlAction, SabineWindowControlRegion,
    Spellcheck, WindowVisibility, overlays_supported, resource_path,
};

/// Common imports for app authors.
pub mod prelude {
    pub use crate::{
        AppChrome, AppEnvironment, CommandError, CommandRequest, CommandResponse, CommandResult,
        SabineColor, SabineError, SabineLifecyclePolicy, SabineProcess, SabineProcessHandle,
        SabineResult, SabineWindow, SabineWindowChrome, TrayIcon, WindowBackgroundEffect,
        WindowInsets, WindowRegion, WindowRegionRect,
    };
}

/// Locks `mutex`, recovering its inner value if another thread panicked while
/// holding it.
pub(crate) fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

/// Runs an internal Sabine child mode selected by `args`.
///
/// Custom entry points should call this before argument parsers, logging,
/// configuration, or other application initialization and return immediately
/// when it yields `true`. The dispatcher recognizes both OSR-host and runtime
/// bootstrap children. Ordinary application arguments return `false` without
/// initializing Sabine.
pub fn dispatch_host_mode_from_args(args: &[std::ffi::OsString]) -> bool {
    launch::dispatch_host_mode_from_args(args)
}
