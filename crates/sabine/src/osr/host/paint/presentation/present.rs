use sabine_platform::WindowEffect;

use crate::render::{DisplayCommand, DisplayList, RectCommand, RoundedRectCommand};
use crate::window::style::Color;

use crate::osr::host::native::OsrNativeHost;
use crate::osr::host::types::uses_sabine_chrome;

impl OsrNativeHost {
    pub(in crate::osr::host) fn present_rendered_surface(&mut self, trace: &str) {
        if self.presented {
            return;
        }
        let Some(window) = self.window.clone() else {
            return;
        };
        self.presented = true;
        crate::osr::host::trace_host(&self.config, trace);
        // Drop any prior effect before binding a new one; Wayland allows only one
        // `ext_background_effect` resource per surface.
        self.effect = None;
        let proxy = self.proxy.clone();
        self.effect = WindowEffect::new(
            &window,
            &self.window_options(),
            std::sync::Arc::new(move || proxy.wake_up()),
        );
        self.update_effect_regions();
        if self.config.visible {
            window.set_visible(true);
            window.set_minimized(false);
            if self.config.active || self.focused {
                crate::osr::host::native::present_window(&window);
            }
            window.request_redraw();
        }
    }

    /// Shows the window with the page's first frame.
    pub(in crate::osr::host) fn present_first_frame(&mut self) {
        if self.render() {
            self.present_rendered_surface("first_paint");
        }
    }

    pub(in crate::osr::host) fn render(&mut self) -> bool {
        if self.resize_held() || self.holds_last_frame() {
            return false;
        }
        if std::mem::take(&mut self.effect_regions_dirty) {
            self.update_effect_regions();
        }
        let scale = self.scale() as f32;
        #[cfg(not(target_os = "macos"))]
        self.lay_out_sheet();
        let width = self.logical_width().max(1.0);
        let height = self.logical_height().max(1.0);
        let mut backdrop = std::mem::take(&mut self.display_list);
        self.fill_backdrop_list(&mut backdrop, width, height);
        let mut ui = std::mem::take(&mut self.ui_display_list);
        self.fill_ui_overlay_list(&mut ui, width, height);
        #[cfg(target_os = "linux")]
        let rendered = {
            let inputs = if ui.commands.is_empty() {
                Vec::new()
            } else {
                self.painted_inputs()
            };
            self.wayland.as_ref().is_some_and(|wayland| {
                wayland.render_chrome(
                    backdrop.clone(),
                    ui.clone(),
                    (self.surface_size.width, self.surface_size.height),
                    (
                        width.round().max(1.0) as i32,
                        height.round().max(1.0) as i32,
                    ),
                    scale,
                    inputs,
                )
            })
        };
        #[cfg(windows)]
        let rendered = self.render_windows_chrome(
            backdrop.clone(),
            ui.clone(),
            (self.surface_size.width, self.surface_size.height),
            scale,
        );
        #[cfg(target_os = "macos")]
        let rendered = self.render_macos_chrome(
            backdrop.clone(),
            ui.clone(),
            (self.surface_size.width, self.surface_size.height),
            scale,
        );
        self.display_list = backdrop;
        self.ui_display_list = ui;
        if !rendered {
            return false;
        }
        self.note_main_frame_presented();
        self.drive_loading_fade();
        true
    }

    pub(in crate::osr::host) fn note_main_frame_presented(&mut self) {
        if !self.main_frame_presented && self.main_surface_ready() && self.loading.is_none() {
            self.main_frame_presented = true;
            crate::osr::host::trace_host(&self.config, "browser.first_paint");
        }
    }

    /// Clears the frame to the window's background. Only a see-through
    /// window with Sabine's rounded chrome draws its tinted backdrop, which
    /// leaves the corners clear.
    fn fill_backdrop(&self, list: &mut DisplayList, width: f32, height: f32) {
        let background = self.background_color();
        if !self.config.transparent {
            list.reset(Color::rgb(background.r, background.g, background.b));
            return;
        }
        if !uses_sabine_chrome(self.config.chrome) {
            list.reset(Color::rgba(0.0, 0.0, 0.0, 0.0));
            return;
        }
        let tint = background.opacity(0.38);
        if self.config.chrome.uses_native_decorations() || !self.rounds_corners() {
            list.reset(tint);
            return;
        }
        list.reset(Color::rgba(0.0, 0.0, 0.0, 0.0));
        list.push(RoundedRectCommand {
            x: 0.0,
            y: 0.0,
            width,
            height,
            radius: 12.0,
            color: tint,
        });
    }

    /// Backdrop, solid opaque underlays, media cutouts, and Sabine titlebar.
    pub(in crate::osr::host) fn fill_backdrop_list(
        &self,
        list: &mut DisplayList,
        width: f32,
        height: f32,
    ) {
        self.fill_backdrop(list, width, height);
        // Solid underlay for opaque regions so glass windows only show blur
        // through the sidebar (or other non-opaque areas), not the content pane.
        for rect in &self.opaque_rects {
            list.push(RectCommand {
                x: rect.x as f32,
                y: rect.y as f32,
                width: rect.width as f32,
                height: rect.height as f32,
                color: self.background_color(),
            });
        }
        #[cfg(target_os = "linux")]
        let holes = self.media.holes().chain(self.native_surfaces.holes());
        #[cfg(not(target_os = "linux"))]
        let holes = self.media.holes();
        for hole in holes {
            list.push(DisplayCommand::Cutout(RoundedRectCommand {
                x: hole.bounds.x as f32,
                y: hole.bounds.y as f32,
                width: hole.bounds.width as f32,
                height: hole.bounds.height as f32,
                radius: hole.radius as f32,
                color: Color::rgba(0.0, 0.0, 0.0, 1.0),
            }));
        }
        self.draw_titlebar(list, width);
    }

    /// Native UI drawn above browser surfaces: loading splash/fade, tooltips,
    /// sheets, permission prompts, and context menus.
    pub(in crate::osr::host) fn fill_ui_overlay_list(
        &self,
        list: &mut DisplayList,
        width: f32,
        height: f32,
    ) {
        list.reset(Color::rgba(0.0, 0.0, 0.0, 0.0));
        if let Some(loading) = self.loading.filter(|loading| loading.splash_shown()) {
            self.draw_loading(list, loading, width, height, 1.0);
            return;
        }
        if !self.main_surface_ready() {
            return;
        }
        if let Some((fade, opacity)) = self
            .loading_fade
            .and_then(|fade| Some((fade, fade.opacity()?)))
        {
            self.draw_loading(list, fade.loading, width, height, opacity);
        }
        self.draw_tooltip(list, width, height);
        #[cfg(not(target_os = "macos"))]
        self.draw_sheet(list);
        self.draw_permission_prompt(list);
        self.draw_popup_menu(list);
    }
}
