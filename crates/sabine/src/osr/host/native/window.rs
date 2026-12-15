use sabine_platform::shell::{
    ActiveEventLoop, ResizeDirection, Theme, WindowAttributes, WindowLevel, dpi::LogicalSize,
};

use crate::osr::host::ui::chrome::resize_direction_at;
use crate::window::style::Color;

use super::OsrNativeHost;

impl OsrNativeHost {
    pub(in crate::osr::host) fn ensure_window(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none() {
            self.create_window(event_loop);
        }
    }

    pub(in crate::osr::host) fn create_window(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        #[cfg(target_os = "linux")]
        let activating = self.pending_activation_token.is_some();
        #[cfg(not(target_os = "linux"))]
        let activating = false;
        let defer_visibility = self.config.visible && !activating;
        self.config.apply_screen_share(event_loop);
        let mut attributes = WindowAttributes {
            title: self.title.shown().to_string(),
            surface_size: Some(LogicalSize::new(
                f64::from(self.config.width),
                f64::from(self.config.height),
            )),
            min_surface_size: Some(LogicalSize::new(
                f64::from(self.config.min_width),
                f64::from(self.config.min_height),
            )),
            max_surface_size: self
                .config
                .max_size
                .map(|size| LogicalSize::new(f64::from(size.width), f64::from(size.height))),
            maximized: self.config.maximized,
            resizable: self.config.resizable,
            decorations: self.config.chrome.uses_native_decorations(),
            visible: self.config.visible && !defer_visibility,
            active: (self.config.active || activating) && !defer_visibility,
            transparent: self.config.transparent,
            window_level: if self.config.always_on_top || self.config.overlay.is_some() {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            },
            ..WindowAttributes::default()
        };
        #[cfg(target_os = "linux")]
        self.add_wayland_attributes(&mut attributes);
        #[cfg(target_os = "macos")]
        {
            attributes.titlebar_overlay = self.config.titlebar_overlay;
        }
        #[cfg(target_os = "windows")]
        {
            attributes.no_redirection_bitmap = self.config.transparent;
            attributes.skip_taskbar = self.config.skip_taskbar;
            crate::desktop::add_app_icon(&mut attributes);
        }
        #[cfg(not(target_os = "linux"))]
        let position = match self.config.overlay {
            Some(overlay) => crate::window::overlay_position(
                event_loop,
                overlay,
                self.config.width,
                self.config.height,
            ),
            None => crate::window::centered_window_position(
                event_loop,
                self.config.width,
                self.config.height,
            ),
        };
        #[cfg(target_os = "linux")]
        let position = crate::window::centered_window_position(
            event_loop,
            self.config.width,
            self.config.height,
        );
        attributes.position = position.map(Into::into);
        let window = match event_loop.create_window(attributes) {
            Ok(window) => window,
            Err(error) if self.config.overlay.is_some() => {
                sabine_runtime::report_error(
                    "window",
                    format!("the overlay could not open: {error}"),
                );
                self.mark_closed();
                return;
            }
            Err(error) => {
                self.fail(format!("Could not create the application window: {error}"));
                self.mark_closed();
                return;
            }
        };
        self.surface_size = window.surface_size();
        self.scale_factor = window.scale_factor();
        self.effect_regions_dirty = true;
        self.occluded = false;
        self.window_generation = self.window_generation.wrapping_add(1);
        self.window = Some(window.clone());
        #[cfg(not(target_os = "linux"))]
        if self.config.overlay.is_some()
            && let Err(error) = window.set_cursor_hittest(false)
        {
            sabine_runtime::report_error(
                "window",
                format!("the overlay could take clicks: {error}"),
            );
        }
        self.attach_accessibility();
        #[cfg(not(target_os = "linux"))]
        self.install_app_menu();
        if let Err(error) = self.media.attach(&window, self.media_viewport()) {
            sabine_runtime::report_error("media", error);
        }
        #[cfg(target_os = "linux")]
        self.native_surfaces.attach(&window, self.media_viewport());
        #[cfg(target_os = "windows")]
        {
            self.taskbar.attach(&window);
            self.watch_cloaking(&window);
        }
        #[cfg(target_os = "macos")]
        {
            self.tablet.attach(&window, self.proxy.clone());
            self.bring_sheet_back();
        }
        #[cfg(target_os = "linux")]
        {
            self.attach_clipboard(&window);
            self.attach_foreign_parent(&window);
            self.place_window(&window);
            self.compositor = sabine_platform::compositor_support(&window);
            self.attach_kestrel_alerts(&window);
        }
        self.restore_ime_state();
        if let Err(error) = self.restore_shortcut_inhibitor() {
            sabine_runtime::report_error(
                "input",
                format!("could not inhibit desktop shortcuts: {error}"),
            );
        }
        self.send_screen_origin();
        self.send_controls_overlay();
        self.refresh_appearance();
        #[cfg(target_os = "linux")]
        self.start_wayland_compositor();
        #[cfg(windows)]
        self.start_windows_compositor();
        #[cfg(target_os = "macos")]
        self.start_macos_compositor();
    }

    #[cfg(target_os = "linux")]
    fn place_window(&mut self, window: &sabine_platform::shell::Window) {
        if self.config.overlay.is_some()
            || (!self.config.skip_taskbar && !self.config.always_on_top)
        {
            return;
        }
        match sabine_platform::WindowPlacement::new(
            window,
            self.config.skip_taskbar,
            self.config.always_on_top,
        ) {
            Ok(placement) => self.placement = Some(placement),
            Err(error) => sabine_runtime::report_error("window", error),
        }
    }

    #[cfg(target_os = "linux")]
    fn add_wayland_attributes(&mut self, attributes: &mut WindowAttributes) {
        attributes.app_id = self
            .config
            .desktop_entry
            .clone()
            .or_else(|| self.config.app_id.clone());
        attributes.activation_token = self.pending_activation_token.take().or_else(|| {
            self.config
                .activation_token
                .take()
                .map(sabine_platform::shell::ActivationToken)
        });
        attributes.tag = self.memory.as_ref().map(|memory| memory.key().to_string());
        attributes.overlay = self.config.overlay.map(overlay_placement);
    }

    /// The corner of the page the system's window controls cover.
    pub(in crate::osr::host) fn controls_overlay(&self) -> serde_json::Value {
        #[cfg(target_os = "macos")]
        if self.config.titlebar_overlay
            && let Some(overlay) = self
                .window
                .as_ref()
                .and_then(|window| sabine_platform::controls_overlay(&window))
        {
            return serde_json::json!({
                "left": overlay.left / self.page_zoom,
                "right": 0,
                "height": overlay.height / self.page_zoom,
            });
        }
        serde_json::json!({ "left": 0, "right": 0, "height": 0 })
    }

    fn send_controls_overlay(&self) {
        self.send_control(format!(
            "SABINE_BRIDGE_EVENT\t\"{}\"\t{}\n",
            sabine_bridge::CONTROLS_OVERLAY_EVENT,
            self.controls_overlay()
        ));
    }

    pub(in crate::osr::host) fn drop_hidden_window(&mut self) {
        self.main_surface = None;
        self.overlays.clear();
        #[cfg(target_os = "linux")]
        {
            self.software_surfaces.clear();
            if let Some(wayland) = &self.wayland {
                wayland.clear_layers();
            }
        }
        #[cfg(windows)]
        self.clear_windows_layers();
        #[cfg(target_os = "macos")]
        self.clear_macos_layers();
        self.pending_resize_paint = None;
        self.drop_presented_window();
    }

    pub(in crate::osr::host) fn unmap_window(&mut self) {
        #[cfg(target_os = "linux")]
        self.drop_presented_window();

        #[cfg(not(target_os = "linux"))]
        if let Some(window) = &self.window {
            window.set_visible(false);
        }
    }

    pub(in crate::osr::host) fn drop_presented_window(&mut self) {
        if let Some(window) = &self.window {
            let scale = crate::render::effective_scale(window.scale_factor());
            self.config.width = (f64::from(self.surface_size.width) / scale)
                .round()
                .max(f64::from(self.config.min_width)) as u32;
            self.config.height = (f64::from(self.surface_size.height) / scale)
                .round()
                .max(f64::from(self.config.min_height)) as u32;
        }
        self.media.detach();
        #[cfg(target_os = "linux")]
        {
            self.surfaces_lost_keyboard();
            self.native_surfaces.detach();
        }
        #[cfg(target_os = "linux")]
        {
            self.placement = None;
            self.put_kestrel_alerts_away();
        }
        self.release_shortcut_inhibitor();
        #[cfg(windows)]
        {
            self.detach_windows_compositor();
            self.menus.detach_window();
            self.touch_keyboard.forget_window();
            self.forget_cloaking();
        }
        #[cfg(target_os = "macos")]
        {
            self.detach_macos_compositor();
            self.tablet.detach();
            self.put_sheet_away();
        }
        self.detach_accessibility();
        #[cfg(target_os = "linux")]
        if let (Some(window), Some(page)) = (&self.window, self.wayland.take()) {
            self.closing_pages.push((window.id(), page));
        }
        self.window = None;
        self.effect = None;
        #[cfg(target_os = "linux")]
        {
            self.exported_window = None;
            self.foreign_parent = None;
        }
        self.presented = false;
        self.hovered_control = None;
        self.pressed_control = None;
        self.cursor.forget_window();
        self.forward_ime(sabine_platform::shell::Ime::Disabled);
    }

    /// The edge Sabine resizes the window from, for windows without system
    /// decorations. AppKit resizes borderless windows from their edges itself,
    /// and so does Kestrel, from just outside them.
    pub(in crate::osr::host) fn resize_edge_under_cursor(&self) -> Option<ResizeDirection> {
        #[cfg(target_os = "linux")]
        let resized_elsewhere = self.compositor.resizes_from_outside;
        #[cfg(not(target_os = "linux"))]
        let resized_elsewhere = cfg!(target_os = "macos");
        let draws_edges = self.config.resizable
            && !self.config.chrome.uses_native_decorations()
            && !resized_elsewhere;
        draws_edges
            .then(|| {
                resize_direction_at(
                    self.cursor_x,
                    self.cursor_y,
                    self.logical_width(),
                    self.logical_height(),
                )
            })
            .flatten()
    }

    #[cfg(target_os = "windows")]
    pub(in crate::osr::host) fn retint_effect(&mut self, theme: Theme) {
        if let Some(effect) = &mut self.effect {
            effect.theme_changed(theme);
        }
    }

    fn current_appearance(
        &self,
    ) -> Option<(
        thermal_desktop::Appearance,
        sabine_platform::BackdropMaterial,
    )> {
        let window = self.window.as_ref()?;
        let backdrop = self
            .effect
            .as_ref()
            .map(sabine_platform::WindowEffect::material)
            .unwrap_or_default();
        Some((
            self.appearance
                .appearance(window.theme() == Some(Theme::Dark)),
            backdrop,
        ))
    }

    /// Tells the page and the app when the desktop's appearance or the
    /// material of the window's glass changed.
    pub(in crate::osr::host) fn refresh_appearance(&mut self) {
        let Some(current) = self.current_appearance() else {
            return;
        };
        let Some(previous) = self.published_appearance.replace(current) else {
            self.publish_appearance(current, true);
            return;
        };
        if previous != current {
            self.publish_appearance(current, previous.0 != current.0);
        }
    }

    fn publish_appearance(
        &mut self,
        (appearance, backdrop): (
            thermal_desktop::Appearance,
            sabine_platform::BackdropMaterial,
        ),
        desktop_changed: bool,
    ) {
        self.send_control(format!(
            "SABINE_BRIDGE_EVENT\t\"{}\"\t{}\n",
            sabine_bridge::APPEARANCE_EVENT,
            appearance_json(appearance, backdrop)
        ));
        if desktop_changed {
            if let Some(window) = &self.window {
                window.request_redraw();
            }
            self.emit_parent_line(&crate::window::appearance_line(appearance));
        }
    }

    pub(in crate::osr::host) fn appearance(&self) -> Option<thermal_desktop::Appearance> {
        self.published_appearance
            .or_else(|| self.current_appearance())
            .map(|(appearance, _)| appearance)
    }

    /// The window's background for the desktop's current appearance.
    pub(in crate::osr::host) fn background_color(&self) -> Color {
        self.config
            .background_color
            .for_scheme(self.appearance().is_none_or(|appearance| appearance.dark))
    }

    pub(in crate::osr::host) fn appearance_json(&self) -> serde_json::Value {
        self.published_appearance
            .or_else(|| self.current_appearance())
            .map_or(serde_json::Value::Null, |(appearance, backdrop)| {
                appearance_json(appearance, backdrop)
            })
    }

    pub(in crate::osr::host) fn set_regions(&mut self, regions: sabine_platform::WindowRegions) {
        self.config.regions = regions;
        self.update_effect_regions();
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    pub(in crate::osr::host) fn set_control_regions(
        &mut self,
        regions: Vec<crate::SabineWindowControlRegion>,
    ) {
        self.config.control_regions = regions;
        if self.update_titlebar_hover()
            && let Some(window) = &self.window
        {
            window.request_redraw();
        }
    }

    pub(in crate::osr::host) fn set_page_zoom(&mut self, zoom: f64) {
        self.page_zoom = zoom;
        self.relayout_media();
        self.update_effect_regions();
        self.send_controls_overlay();
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    pub(in crate::osr::host) fn set_square_corners(&mut self, square: bool) {
        if self.square_corners == square {
            return;
        }
        self.square_corners = square;
        self.update_effect_regions();
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    pub(in crate::osr::host) fn update_effect_regions(&mut self) {
        let options = self.window_options();
        let width = self.logical_width().round().max(1.0) as i32;
        let height = self.logical_height().round().max(1.0) as i32;
        self.opaque_rects = options
            .regions
            .opaque
            .as_ref()
            .filter(|_| self.config.transparent)
            .map(|opaque| opaque.resolved_rects(width, height))
            .unwrap_or_default();
        #[cfg(target_os = "linux")]
        let holes = self.media.holes().chain(self.native_surfaces.holes());
        #[cfg(not(target_os = "linux"))]
        let holes = self.media.holes();
        let holes = holes
            .map(|hole| {
                let surface = hole.surface;
                sabine_platform::WindowRegionRect::new(
                    surface.x,
                    surface.y,
                    surface.width,
                    surface.height,
                )
            })
            .collect::<Vec<_>>();
        if let Some(effect) = &mut self.effect {
            effect.update(&options, width, height, &holes);
            #[cfg(target_os = "linux")]
            if let Some(wayland) = &self.wayland {
                wayland.regions_changed();
            }
        }
    }
}

fn appearance_json(
    appearance: thermal_desktop::Appearance,
    backdrop: sabine_platform::BackdropMaterial,
) -> serde_json::Value {
    serde_json::json!({
        "colorScheme": if appearance.dark { "dark" } else { "light" },
        "accentColor": appearance.accent_hex(),
        "backdrop": backdrop.as_str(),
    })
}

#[cfg(target_os = "linux")]
fn overlay_placement(overlay: crate::SabineOverlay) -> sabine_platform::shell::OverlayPlacement {
    use crate::SabineOverlayAnchor::*;
    use sabine_platform::shell::WindowAnchor;
    let anchor = match overlay.anchor {
        Top => WindowAnchor::Top,
        TopLeft => WindowAnchor::TopLeft,
        TopRight => WindowAnchor::TopRight,
        Bottom => WindowAnchor::Bottom,
        BottomLeft => WindowAnchor::BottomLeft,
        BottomRight => WindowAnchor::BottomRight,
        Left => WindowAnchor::Left,
        Right => WindowAnchor::Right,
        Center => WindowAnchor::Center,
    };
    sabine_platform::shell::OverlayPlacement {
        anchor,
        margin: overlay.margin,
    }
}
