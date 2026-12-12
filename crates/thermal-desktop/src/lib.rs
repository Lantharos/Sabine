//! The desktop services an app uses beside its windows, whatever draws them:
//! notifications, appearance, idle and power, sleep blocking, recent
//! documents, secrets, links and folders, and the tray and shortcut types.

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
compile_error!("Thermal supports Linux, macOS, and Windows desktop targets");

mod integration;
mod launcher;
#[cfg(target_os = "linux")]
mod linux;
mod notifications;
mod recent;
pub mod secrets;
mod session;
pub mod shell;
mod tasks;

pub use integration::{
    AutostartEntry, DeepLinkRegistration, GlobalShortcutActivation, GlobalShortcutFailure,
    GlobalShortcutRegistration, NativeMessagingHost, PlatformEvent, Shortcut, ShortcutModifiers,
    SingleInstanceActivation, SingleInstancePolicy, TrayActivation, TrayIcon, TrayMenuItem,
    TrayMenuItemKind,
};
pub use launcher::{AppBadge, AppProgress};
#[cfg(target_os = "linux")]
pub use linux::{portal, session_bus, session_bus_builder, set_session_bus_address};
pub use notifications::{
    Notification, NotificationAction, NotificationEvent, NotificationEvents, Notifier, Urgency,
};
pub use recent::RecentDocuments;
pub use session::appearance::{Appearance, AppearanceWatcher};
pub use session::idle::{IdleEvents, IdleState, IdleWatch};
pub use session::power::{
    PowerEvent, PowerEvents, PowerSource, PowerState, PowerStatus, PowerWatcher,
};
pub use session::sleep::SleepBlocker;
pub use tasks::async_runtime;
