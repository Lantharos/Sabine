use std::time::Duration;

use sabine_bridge::{BridgeRegistry, ContentSecurity};
use sabine_platform::{WindowBackdrop, WindowBackgroundEffect, WindowRegionRect, WindowRegions};
use sabine_runtime::RuntimeConfig;
use sabine_service::AppUpdateConfig;
use thermal_desktop::{
    AutostartEntry, DeepLinkRegistration, GlobalShortcutRegistration, NativeMessagingHost,
    SingleInstancePolicy, TrayIcon,
};

use crate::launch::browser::BrowserOptions;
use crate::window::style::SchemeColor;
use crate::{SabineError, SabineResult};

/// How long a launching window with a loading screen waits before showing it.
pub(crate) const DEFAULT_SPLASH_DELAY: Duration = Duration::from_millis(1_500);

#[derive(Clone, Debug)]
pub(crate) struct SabineWindowConfig {
    pub entry: Option<String>,
    pub url: Option<String>,
    pub dev_url: Option<String>,
    pub content_suffix: String,
    pub app_id: Option<String>,
    pub app_version: Option<String>,
    pub app_update: Option<AppUpdateConfig>,
    #[cfg(target_os = "linux")]
    pub sandbox: Option<sabine_service::Sandbox>,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub min_width: u32,
    pub min_height: u32,
    pub max_size: Option<sabine_bridge::WindowSize>,
    /// The share of the screen's width and height the window opens at, in
    /// place of `width` and `height`.
    pub screen_share: Option<(f64, f64)>,
    pub maximized: bool,
    /// The window opens at the size and maximized state it closed with.
    pub remember_size: bool,
    pub resizable: bool,
    pub visible: bool,
    pub active: bool,
    pub hide_on_blur: bool,
    pub hide_on_close: bool,
    /// The app launches without its window and keeps running when the window
    /// closes; activating the app opens the window.
    pub background: bool,
    pub skip_taskbar: bool,
    pub always_on_top: bool,
    /// Shown as an overlay: above every other window, full-screen ones
    /// included, taking neither focus nor the pointer.
    pub overlay: Option<super::SabineOverlay>,
    /// Another app's window this one stays over, as the desktop portal names
    /// it.
    #[cfg(target_os = "linux")]
    pub parent_window: Option<String>,
    #[cfg(target_os = "linux")]
    pub modal: bool,
    /// The desktop entry the desktop shows the window as, when it isn't the
    /// app's own.
    #[cfg(target_os = "linux")]
    pub desktop_entry: Option<String>,
    pub transparent: bool,
    pub background_color: SchemeColor,
    /// How long a launching window waits for its page before showing Sabine's
    /// loading screen. Without it, the window appears with its first frame.
    pub splash: Option<Duration>,
    pub chrome: SabineWindowChrome,
    /// The page extends under a transparent macOS titlebar that keeps the
    /// system's traffic lights.
    pub titlebar_overlay: bool,
    pub background_effect: WindowBackgroundEffect,
    pub backdrop: WindowBackdrop,
    pub regions: WindowRegions,
    pub drag_regions: Vec<WindowRegionRect>,
    pub drag_exclusion_regions: Vec<WindowRegionRect>,
    pub control_regions: Vec<SabineWindowControlRegion>,
    /// The app menu bar, which the window that launches the app starts every
    /// window with.
    pub app_menu: Vec<crate::MenuItem>,
    pub desktop_services: DesktopServiceConfig,
    pub documents: DocumentTypes,
    pub lifecycle: SabineLifecyclePolicy,
    pub runtime: RuntimeConfig,
    /// `standalone` in the bundled `Sabine.toml`: the app ships its own
    /// Chromium and host and never uses the Sabine installed on the computer.
    pub(crate) standalone: bool,
    pub bridge: BridgeRegistry,
    pub security: ContentSecurity,
    pub local_files: bool,
    /// What the app's pages may ask the person for.
    pub permissions: Vec<sabine_service::DeclaredPermission>,
    /// The name `Sabine.toml` gives the app, which its windows' titles may not be.
    #[cfg(target_os = "linux")]
    pub(crate) app_name: Option<String>,
    /// What the app's sound is to the sound server, from its categories.
    #[cfg(target_os = "linux")]
    pub(crate) sound_role: Option<&'static str>,
    pub spellcheck: Spellcheck,
    pub browser: BrowserOptions,
    pub crash_upload_url: Option<String>,
    pub logging: Option<crate::Logging>,
    pub listeners: super::WindowListeners,
    pub launched: Option<super::LaunchListener>,
    pub quit: Option<super::QuitListener>,
    pub desktop_events: Option<super::DesktopEventListener>,
}

impl Default for SabineWindowConfig {
    fn default() -> Self {
        Self {
            entry: None,
            url: None,
            dev_url: None,
            content_suffix: String::new(),
            app_id: None,
            app_version: None,
            app_update: None,
            #[cfg(target_os = "linux")]
            sandbox: None,
            title: "Sabine".to_string(),
            width: 900,
            height: 640,
            min_width: 420,
            min_height: 280,
            max_size: None,
            screen_share: None,
            maximized: false,
            remember_size: false,
            resizable: true,
            visible: true,
            active: true,
            hide_on_blur: false,
            hide_on_close: false,
            background: false,
            skip_taskbar: false,
            always_on_top: false,
            overlay: None,
            #[cfg(target_os = "linux")]
            parent_window: None,
            #[cfg(target_os = "linux")]
            modal: false,
            #[cfg(target_os = "linux")]
            desktop_entry: None,
            transparent: false,
            background_color: SchemeColor::WINDOW,
            splash: None,
            chrome: SabineWindowChrome::System,
            titlebar_overlay: false,
            background_effect: WindowBackgroundEffect::None,
            backdrop: WindowBackdrop::default(),
            regions: WindowRegions::default(),
            drag_regions: Vec::new(),
            drag_exclusion_regions: Vec::new(),
            control_regions: Vec::new(),
            app_menu: Vec::new(),
            desktop_services: DesktopServiceConfig::default(),
            documents: DocumentTypes::default(),
            lifecycle: SabineLifecyclePolicy::default(),
            runtime: RuntimeConfig::default(),
            standalone: false,
            bridge: BridgeRegistry::default(),
            security: ContentSecurity::default(),
            local_files: false,
            permissions: Vec::new(),
            #[cfg(target_os = "linux")]
            app_name: None,
            #[cfg(target_os = "linux")]
            sound_role: None,
            spellcheck: Spellcheck::default(),
            browser: BrowserOptions::default(),
            crash_upload_url: None,
            logging: None,
            listeners: super::WindowListeners::default(),
            launched: None,
            quit: None,
            desktop_events: None,
        }
    }
}

impl SabineWindowConfig {
    pub(crate) fn validate(&self) -> SabineResult<()> {
        if self.overlay.is_some() && !super::overlays_supported() {
            return Err(SabineError::CreationFailed {
                message:
                    "This desktop can't show overlays; check sabine::overlays_supported() first"
                        .into(),
            });
        }
        for registration in &self.desktop_services.deep_links {
            registration
                .validate()
                .map_err(|message| SabineError::CreationFailed { message })?;
        }
        sabine_service::manifest::AppAction::validate_all(&self.desktop_services.app_actions)
            .map_err(|message| SabineError::CreationFailed { message })?;
        let app_id = self.app_id.as_deref().map(str::trim).unwrap_or_default();
        if !sabine_service::valid_app_id(app_id) {
            return Err(SabineError::CreationFailed {
                message: "the app needs an id of letters, digits, dots, hyphens and underscores: set `id` or `name` in Sabine.toml, or call .app_id(...)"
                    .to_string(),
            });
        }
        if let Some(entry) = self
            .desktop_services
            .autostart
            .as_ref()
            .filter(|entry| entry.id != app_id)
        {
            return Err(SabineError::CreationFailed {
                message: format!(
                    "autostart entry `{}` must use the app id `{app_id}` so uninstalling the app removes it",
                    entry.id
                ),
            });
        }
        crate::menu::check(&self.app_menu)
            .map_err(|message| SabineError::CreationFailed { message })?;
        if self.title.trim().is_empty() {
            return Err(SabineError::CreationFailed {
                message: "window title cannot be empty".to_string(),
            });
        }
        if self.width == 0 || self.height == 0 || self.min_width == 0 || self.min_height == 0 {
            return Err(SabineError::CreationFailed {
                message: "window and minimum dimensions must be greater than zero".to_string(),
            });
        }
        if let Some(max) = self.max_size
            && (max.width < self.min_width || max.height < self.min_height)
        {
            return Err(SabineError::CreationFailed {
                message: "the maximum window size cannot be smaller than the minimum".to_string(),
            });
        }
        match (self.entry.is_some(), self.url.is_some()) {
            (false, false) => {
                return Err(SabineError::CreationFailed {
                    message:
                        "configure one production content source with .entry(...) or .url(...)"
                            .to_string(),
                });
            }
            (true, true) => {
                return Err(SabineError::CreationFailed {
                    message: ".entry(...) and .url(...) are mutually exclusive".to_string(),
                });
            }
            _ => {}
        }
        if self
            .crash_upload_url
            .as_deref()
            .is_some_and(|url| url::Url::parse(url).map_or(true, |url| url.scheme() != "https"))
        {
            return Err(SabineError::CreationFailed {
                message: "crash reports upload only to an https URL".to_string(),
            });
        }
        if let Some(languages) = &self.spellcheck.languages {
            sabine_service::validate_spellcheck_languages(languages)
                .map_err(|message| SabineError::CreationFailed { message })?;
        }
        crate::window::origins::check(self)
    }

    /// The names of the permissions the app's pages may ask for.
    pub(crate) fn permission_names(&self) -> Vec<&'static str> {
        self.permissions
            .iter()
            .map(|declared| declared.permission.as_str())
            .collect()
    }

    /// Directory served at `sabine://app/` when the window shows a local entry.
    pub(crate) fn web_root(&self) -> SabineResult<Option<std::path::PathBuf>> {
        if self.dev_url.is_some() || self.url.is_some() {
            return Ok(None);
        }
        self.entry
            .as_deref()
            .map(|entry| crate::launch::local_entry(entry).map(|entry| entry.root))
            .transpose()
    }

    pub fn dev_mode(&self) -> bool {
        crate::AppEnvironment::current() == crate::AppEnvironment::Development
    }

    /// Whether this run uses only what the app ships. Development runs use
    /// the computer's Sabine, as every other app's do.
    pub(crate) fn standalone(&self) -> bool {
        self.standalone && !self.dev_mode()
    }

    pub fn effective_remote_devtools_port(&self) -> Option<u16> {
        self.browser.effective_remote_devtools_port(self.dev_mode())
    }

    /// Whether the app's pages can join a shared runtime: the app uses the
    /// computer's Sabine, its Chromium flags are the same as every other
    /// app's, and neither an app sandbox, which the runtime's service can't
    /// reach into, nor Sabine's own confinement, which a runtime started
    /// outside the app never inherits, holds it.
    #[cfg(target_os = "linux")]
    pub(crate) fn shares_runtime(&self) -> bool {
        !self.browser.separate_runtime
            && !self.dev_mode()
            && !self.standalone
            && !crate::launch::sandbox::in_app_sandbox()
            && !crate::launch::confine::applies(self)
            && self.effective_remote_devtools_port().is_none()
    }

    /// The keyring when the app reaches it, which an app Sabine confines does
    /// only when its `[sandbox]` talks to the Secret Service.
    #[cfg(target_os = "linux")]
    pub(crate) fn password_store(&self) -> crate::launch::browser::PasswordStore {
        use crate::launch::browser::PasswordStore;
        match &self.sandbox {
            Some(sabine_service::Sandbox::Confined { talk, .. })
                if crate::launch::confine::applies(self)
                    && !talk
                        .iter()
                        .any(|name| name == thermal_desktop::secrets::SECRET_SERVICE) =>
            {
                PasswordStore::Basic
            }
            _ => PasswordStore::Keyring,
        }
    }

    /// Whether the browser forwards the console messages of the app's pages.
    pub(crate) fn logs_page_console(&self) -> bool {
        self.logging
            .as_ref()
            .is_some_and(crate::Logging::forwards_page_console)
    }

    /// Whether pages in this window can play video on native surfaces.
    pub(crate) fn native_media(&self) -> bool {
        crate::media::supported(self)
    }

    /// Whether pages in this window can place native surfaces, which show
    /// through the page like native media and exist on Linux only.
    pub(crate) fn native_surfaces(&self) -> bool {
        cfg!(target_os = "linux") && crate::media::supported(self)
    }
}

/// Spellchecking in a window's pages. What stays unset keeps what the app's
/// profile has, which pages may have changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spellcheck {
    pub enabled: Option<bool>,
    /// Languages such as `en-US`, the first one also suggesting
    /// corrections first.
    pub languages: Option<Vec<String>>,
}

impl Spellcheck {
    pub(crate) fn to_json(&self) -> serde_json::Value {
        serde_json::json!({ "enabled": self.enabled, "languages": self.languages })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SabineLifecyclePolicy {
    pub active_frame_rate: u32,
    pub background_frame_rate: u32,
    /// The page suspends while the window is out of sight: minimized, or
    /// covered where the desktop reports it.
    pub suspend_on_occluded: bool,
    pub suspend_on_blur: bool,
    /// How long a window stays out of sight before its page is frozen and its
    /// memory trimmed. Pages playing audio or video, in a call, or running an
    /// activity that keeps them running are never frozen.
    pub freeze_after: Option<Duration>,
    pub retain_hidden_frame: bool,
}

impl Default for SabineLifecyclePolicy {
    fn default() -> Self {
        Self {
            active_frame_rate: 0,
            background_frame_rate: 5,
            suspend_on_occluded: true,
            suspend_on_blur: false,
            freeze_after: None,
            retain_hidden_frame: false,
        }
    }
}

impl SabineLifecyclePolicy {
    pub fn browser_tab() -> Self {
        Self {
            freeze_after: Some(Duration::from_secs(300)),
            ..Self::default()
        }
    }

    pub fn hidden_window() -> Self {
        Self {
            background_frame_rate: 1,
            suspend_on_blur: true,
            freeze_after: Some(Duration::from_secs(60)),
            retain_hidden_frame: true,
            ..Self::default()
        }
    }
}

/// The document types an app opens, from `mime_types` and
/// `[app.extensions]` in its manifest.
#[derive(Clone, Debug, Default)]
pub struct DocumentTypes {
    #[cfg(target_os = "linux")]
    pub types: Vec<String>,
    pub extensions: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct DesktopServiceConfig {
    pub tray_icon: Option<TrayIcon>,
    pub autostart: Option<AutostartEntry>,
    pub global_shortcuts: Vec<GlobalShortcutRegistration>,
    pub deep_links: Vec<DeepLinkRegistration>,
    pub native_messaging_hosts: Vec<NativeMessagingHost>,
    pub single_instance_id: Option<String>,
    pub single_instance_policy: Option<SingleInstancePolicy>,
    /// From `[[app.actions]]` in `Sabine.toml`, which also lists them in the
    /// app's Linux desktop entry when it is bundled.
    pub app_actions: Vec<sabine_service::manifest::AppAction>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SabineWindowChrome {
    #[default]
    System,
    Sabine,
    /// No titlebar or frame; the page draws and handles everything.
    Frameless,
}

impl SabineWindowChrome {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "system" => Some(Self::System),
            "sabine" => Some(Self::Sabine),
            "frameless" => Some(Self::Frameless),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Sabine => "sabine",
            Self::Frameless => "frameless",
        }
    }

    pub fn uses_native_decorations(self) -> bool {
        matches!(self, Self::System)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SabineWindowControlAction {
    Minimize,
    Maximize,
    Close,
}

impl SabineWindowControlAction {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "minimize" => Some(Self::Minimize),
            "maximize" => Some(Self::Maximize),
            "close" => Some(Self::Close),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Minimize => "minimize",
            Self::Maximize => "maximize",
            Self::Close => "close",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SabineWindowControlRegion {
    pub action: SabineWindowControlAction,
    pub rect: WindowRegionRect,
}

impl SabineWindowControlRegion {
    pub fn new(action: SabineWindowControlAction, rect: WindowRegionRect) -> Self {
        Self { action, rect }
    }
}

#[cfg(test)]
mod tests {
    use crate::window::SabineWindow;

    #[test]
    fn rejects_ambiguous_content_sources() {
        let window = SabineWindow::new()
            .app_id("com.sabine.notes")
            .entry("ui/index.html")
            .url("https://example.com");

        assert!(window.config.validate().is_err());
    }
}
