mod app_chrome;
mod bridge;
mod diagnostics;
mod listeners;
mod menus;
mod page;

use std::time::Duration;

use sabine_bridge::ContentSecurity;
use sabine_platform::{
    AutostartEntry, BackdropPreference, BackdropRole, DeepLinkRegistration,
    GlobalShortcutRegistration, NativeMessagingHost, SingleInstancePolicy, TrayIcon,
    WindowBackdrop, WindowBackgroundEffect, WindowRegion, WindowRegionRect, WindowRegions,
};
use sabine_runtime::RuntimeConfig;

use super::config::DEFAULT_SPLASH_DELAY;
use super::{
    SabineColor, SabineLifecyclePolicy, SabineWindow, SabineWindowChrome,
    SabineWindowControlAction, SabineWindowControlRegion,
};
use crate::window::origins::{allow_origin, allow_url_origin};
use crate::window::style::SchemeColor;
pub use app_chrome::AppChrome;

impl SabineWindow {
    pub fn entry(mut self, path: impl Into<String>) -> Self {
        self.config.entry = Some(path.into());
        self
    }

    pub fn url(mut self, url: impl Into<String>) -> Self {
        let url = url.into();
        allow_url_origin(&mut self.config.security, &url);
        self.config.url = Some(url);
        self
    }

    /// Appends a query string or fragment to the page the window opens.
    pub fn content_suffix(mut self, suffix: impl AsRef<str>) -> Self {
        self.config.content_suffix.push_str(suffix.as_ref());
        self
    }

    /// Enables Chrome remote debugging on the given port.
    ///
    /// Development runs enable remote DevTools automatically on port 9222, or on
    /// `SABINE_DEVTOOLS_PORT` when it is set. Attach from Chrome at `chrome://inspect` or
    /// open `http://127.0.0.1:9222`.
    pub fn debug(mut self, port: u16) -> Self {
        self.config.browser.remote_devtools_port = Some(port);
        self
    }

    /// Linux only: enable VA-API hardware video decode for WebCodecs/MSE.
    ///
    /// Disabled by default (driver paths are crash-prone on many GPUs).
    #[cfg(target_os = "linux")]
    pub fn vaapi_hardware_decode(mut self, enabled: bool) -> Self {
        self.config.browser.vaapi_hardware_decode = enabled;
        self
    }

    /// Linux only: whether the app's pages run in the Chromium Sabine apps
    /// share, which is the default. Without it the app starts its own.
    #[cfg(target_os = "linux")]
    pub fn shared_runtime(mut self, enabled: bool) -> Self {
        self.config.browser.separate_runtime = !enabled;
        self
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.config.title = title.into();
        self
    }

    pub fn app_id(mut self, app_id: impl Into<String>) -> Self {
        self.config.app_id = Some(app_id.into());
        self
    }

    pub fn app_version(mut self, version: impl Into<String>) -> Self {
        self.config.app_version = Some(version.into());
        self
    }

    pub fn size(mut self, width: u32, height: u32) -> Self {
        self.config.width = width;
        self.config.height = height;
        self
    }

    pub fn min_size(mut self, width: u32, height: u32) -> Self {
        self.config.min_width = width;
        self.config.min_height = height;
        self
    }

    pub fn max_size(mut self, width: u32, height: u32) -> Self {
        self.config.max_size = Some(sabine_bridge::WindowSize::new(width, height));
        self
    }

    /// Opens the window at a share of the screen it opens on, such as `0.7`
    /// of its width and `0.8` of its height, no smaller than
    /// [`Self::min_size`] and no larger than [`Self::size`], which is also the
    /// size where Sabine can't tell the screen's. A small screen gets a
    /// smaller window, and a large one doesn't get a stretched one.
    pub fn screen_share(mut self, width: f64, height: f64) -> Self {
        self.config.screen_share = Some((width, height));
        self
    }

    pub fn fixed_size(mut self, width: u32, height: u32) -> Self {
        self.config.width = width;
        self.config.height = height;
        self.config.min_width = width;
        self.config.min_height = height;
        self.config.resizable = false;
        self
    }

    pub fn maximized(mut self, maximized: bool) -> Self {
        self.config.maximized = maximized;
        self
    }

    /// Opens the window at the size and maximized state it last closed with,
    /// starting from [`Self::size`] and [`Self::maximized`] the first time.
    pub fn remember_size(mut self) -> Self {
        self.config.remember_size = true;
        self
    }

    pub fn resizable(mut self, resizable: bool) -> Self {
        self.config.resizable = resizable;
        self
    }

    pub fn visible(mut self, visible: bool) -> Self {
        self.config.visible = visible;
        if !visible {
            self.apply_hidden_lifecycle_defaults();
        }
        self
    }

    pub fn hidden(self) -> Self {
        self.visible(false).active(false)
    }

    pub fn active(mut self, active: bool) -> Self {
        self.config.active = active;
        self
    }

    pub fn hide_on_blur(mut self, enabled: bool) -> Self {
        self.config.hide_on_blur = enabled;
        if enabled {
            self.apply_hidden_lifecycle_defaults();
        }
        self
    }

    pub fn hide_on_close(mut self, enabled: bool) -> Self {
        self.config.hide_on_close = enabled;
        self
    }

    /// Keeps the window off the Windows taskbar, the app out of the macOS Dock,
    /// and the window out of the taskbar and switcher on Wayland compositors
    /// that offer `kestrel_window_v1`.
    pub fn skip_taskbar(mut self, enabled: bool) -> Self {
        self.config.skip_taskbar = enabled;
        self
    }

    /// Keeps the window above others on Windows, macOS, and Wayland
    /// compositors that offer `kestrel_window_v1`.
    pub fn always_on_top(mut self, always_on_top: bool) -> Self {
        self.config.always_on_top = always_on_top;
        self
    }

    /// Shows the window as an overlay, such as a hint over a game, at
    /// `placement` on the screen: transparent and frameless, above every
    /// other window, full-screen ones included, out of the taskbar, and
    /// leaving focus and the pointer to what is below. On Linux it is a
    /// surface on the overlay layer of `wlr-layer-shell`, which Kestrel offers
    /// sandboxed apps only when they may record windows; on Windows and macOS a
    /// topmost window that never activates and lets clicks through.
    pub fn overlay(mut self, placement: crate::SabineOverlay) -> Self {
        self.config.show_as_overlay(placement);
        self
    }

    /// Linux only: keeps the window over another window, of another app or
    /// of this one, as a dialog of it. `identifier` names that window the way
    /// the desktop portal's `parent_window` argument and a page's
    /// `appWindow.identifier()` do, `wayland:<handle>` with a handle exported
    /// through `xdg_foreign`. Other identifiers leave the window on its own.
    #[cfg(target_os = "linux")]
    pub fn parent_window(mut self, identifier: impl Into<String>) -> Self {
        self.config.parent_window = Some(identifier.into());
        self
    }

    /// Linux only: keeps people from using the window's
    /// [`Self::parent_window`] while this one is open, on compositors that
    /// offer `xdg_wm_dialog_v1`.
    #[cfg(target_os = "linux")]
    pub fn modal(mut self, modal: bool) -> Self {
        self.config.modal = modal;
        self
    }

    /// Linux only: shows the window as the app of another desktop entry, with
    /// its name and icon, such as a part of the app that people know by a
    /// name of its own. The window still keeps the app's data and settings.
    #[cfg(target_os = "linux")]
    pub fn desktop_entry(mut self, id: impl Into<String>) -> Self {
        self.config.desktop_entry = Some(id.into());
        self
    }

    pub fn transparent(mut self, transparent: bool) -> Self {
        self.config.transparent = transparent;
        if !transparent {
            self.config.background_effect = WindowBackgroundEffect::None;
            self.config.regions.blur = None;
        }
        self
    }

    /// Sets the app's natural background used before its first web frame and
    /// by Sabine's native startup and resume surfaces, in both light and dark
    /// appearances.
    pub fn background_color(mut self, color: SabineColor) -> Self {
        self.config.background_color = SchemeColor::same(color);
        self
    }

    /// Sets the app's natural background for the desktop's light and dark
    /// appearances. The window follows the appearance as it changes.
    pub fn background_colors(mut self, light: SabineColor, dark: SabineColor) -> Self {
        self.config.background_color = SchemeColor { light, dark };
        self
    }

    /// Shows Sabine's loading screen when the page takes longer than 1.5
    /// seconds to appear, and 120 milliseconds into a reload. Without it, a
    /// window appears with its page's first frame and keeps its last frame
    /// while the page reloads.
    pub fn splash(mut self, enabled: bool) -> Self {
        self.config.splash = enabled.then_some(DEFAULT_SPLASH_DELAY);
        self
    }

    /// Shows Sabine's loading screen when a launch takes longer than `delay`.
    pub fn splash_after(mut self, delay: Duration) -> Self {
        self.config.splash = Some(delay);
        self
    }

    pub fn frameless(mut self) -> Self {
        self.config.chrome = SabineWindowChrome::Frameless;
        self
    }

    pub fn system_chrome(mut self) -> Self {
        self.config.chrome = SabineWindowChrome::System;
        self
    }

    pub fn chrome(mut self, chrome: SabineWindowChrome) -> Self {
        self.config.chrome = chrome;
        self
    }

    pub fn glass(self) -> Self {
        self.background_effect(WindowBackgroundEffect::Glass)
    }

    pub fn background_effect(mut self, effect: WindowBackgroundEffect) -> Self {
        self.config.background_effect = effect;
        if effect.requires_transparency() {
            self.config.transparent = true;
        }
        self
    }

    /// Says what the window's glass is for and which material it would like.
    /// Kestrel gives glass the material people chose for its kind of surface,
    /// or the one asked for, and pages hear which through
    /// `system.appearance().backdrop`. Pages draw no tint of their own over
    /// Maris or Niko glass, and a light one over Rina.
    pub fn backdrop(mut self, role: BackdropRole, preference: BackdropPreference) -> Self {
        self.config.backdrop = WindowBackdrop { role, preference };
        self
    }

    pub fn regions(mut self, regions: WindowRegions) -> Self {
        self.config.regions = regions;
        self
    }

    pub fn blur_region(mut self, region: WindowRegion) -> Self {
        self.config.regions.blur = Some(region);
        self
    }

    pub fn opaque_region(mut self, region: WindowRegion) -> Self {
        self.config.regions.opaque = Some(region);
        self
    }

    pub fn input_region(mut self, region: WindowRegion) -> Self {
        self.config.regions.input = Some(region);
        self
    }

    pub fn drag_region(mut self, rect: WindowRegionRect) -> Self {
        self.config.drag_regions.push(rect);
        self
    }

    pub fn drag_exclusion_region(mut self, rect: WindowRegionRect) -> Self {
        self.config.drag_exclusion_regions.push(rect);
        self
    }

    pub fn titlebar_drag_region(self, height: i32) -> Self {
        self.drag_region(WindowRegionRect::new(0, 0, i32::MAX, height))
    }

    pub fn control_region(
        mut self,
        action: SabineWindowControlAction,
        rect: WindowRegionRect,
    ) -> Self {
        self.config
            .control_regions
            .push(SabineWindowControlRegion::new(action, rect));
        self
    }

    pub fn tray_icon(mut self, icon: TrayIcon) -> Self {
        self.config.desktop_services.tray_icon = Some(icon);
        self
    }

    pub fn autostart(mut self, entry: AutostartEntry) -> Self {
        self.config.desktop_services.autostart = Some(entry);
        self
    }

    pub fn global_shortcut(mut self, registration: GlobalShortcutRegistration) -> Self {
        self.config
            .desktop_services
            .global_shortcuts
            .push(registration);
        self
    }

    pub(crate) fn deep_link(mut self, registration: DeepLinkRegistration) -> Self {
        self.config.desktop_services.deep_links.push(registration);
        self
    }

    pub fn native_messaging_host(mut self, host: NativeMessagingHost) -> Self {
        self.config
            .desktop_services
            .native_messaging_hosts
            .push(host);
        self
    }

    pub fn single_instance(mut self, policy: SingleInstancePolicy) -> Self {
        self.config.desktop_services.single_instance_policy = Some(policy);
        self
    }

    /// Names the instance later launches hand off to, instead of the app id.
    /// It only names it: [`Self::single_instance`] turns handing off on.
    pub fn single_instance_id(mut self, id: impl Into<String>) -> Self {
        self.config.desktop_services.single_instance_id = Some(id.into());
        self
    }

    pub fn lifecycle_policy(mut self, lifecycle: SabineLifecyclePolicy) -> Self {
        self.config.lifecycle = lifecycle;
        self
    }

    pub fn active_frame_rate(mut self, frame_rate: u32) -> Self {
        self.config.lifecycle.active_frame_rate = frame_rate;
        self
    }

    pub fn background_frame_rate(mut self, frame_rate: u32) -> Self {
        self.config.lifecycle.background_frame_rate = frame_rate.max(1);
        self
    }

    pub fn suspend_on_occluded(mut self, enabled: bool) -> Self {
        self.config.lifecycle.suspend_on_occluded = enabled;
        self
    }

    pub fn suspend_on_blur(mut self, enabled: bool) -> Self {
        self.config.lifecycle.suspend_on_blur = enabled;
        self
    }

    /// Freezes the page and trims its memory once the window has been out of
    /// sight this long. Playing media, calls and activities that keep the page
    /// running hold it off.
    pub fn freeze_after(mut self, duration: Duration) -> Self {
        self.config.lifecycle.freeze_after = Some(duration);
        self
    }

    pub fn disable_freezing(mut self) -> Self {
        self.config.lifecycle.freeze_after = None;
        self
    }

    pub fn retain_hidden_frame(mut self, enabled: bool) -> Self {
        self.config.lifecycle.retain_hidden_frame = enabled;
        self
    }

    fn apply_hidden_lifecycle_defaults(&mut self) {
        self.config.lifecycle.suspend_on_blur = true;
        self.config.lifecycle.background_frame_rate = 1;
        self.config.lifecycle.retain_hidden_frame = true;
    }

    pub fn runtime(mut self, runtime: RuntimeConfig) -> Self {
        self.config.runtime = runtime;
        self
    }

    pub fn security(mut self, security: ContentSecurity) -> Self {
        self.config.security = security;
        self
    }

    /// Lets the page load any file the user can read through
    /// `sabine://file/<absolute path>`. Local pages cannot reach other files
    /// unless this is enabled.
    pub fn local_files(mut self, enabled: bool) -> Self {
        self.config.local_files = enabled;
        self
    }

    pub fn allowed_origin(mut self, origin: impl Into<String>) -> Self {
        allow_origin(&mut self.config.security, origin.into());
        self
    }
}
