mod messages;

use std::time::Instant;

use crate::render::{
    DisplayList, RectCommand, RoundedRectCommand, TextAlign, TextCommand, TextWeight,
};

use crate::osr::host::native::OsrNativeHost;
use crate::osr::host::types::{
    LOADING_ANIMATION_INTERVAL, LOADING_MESSAGE_INTERVAL, NativeLoading,
};
use crate::osr::host::ui::surface::Palette;
use messages::loading_message;

impl OsrNativeHost {
    pub(in crate::osr::host) fn draw_loading(
        &self,
        list: &mut DisplayList,
        loading: NativeLoading,
        width: f32,
        height: f32,
        opacity: f32,
    ) {
        let text = Palette::new(self.appearance()).text;
        let content_y = self.titlebar_height();
        let content_height = (height - content_y).max(1.0);
        list.push(RectCommand {
            x: 0.0,
            y: content_y,
            width,
            height: content_height,
            color: self.background_color().opacity(opacity),
        });
        let center_y = content_y + content_height * 0.5;
        list.push(TextCommand {
            text: loading_message(
                loading.message_seed,
                (loading.started.elapsed().as_millis() / LOADING_MESSAGE_INTERVAL.as_millis())
                    as u64,
            )
            .into(),
            x: 24.0,
            y: center_y - 30.0,
            width: (width - 48.0).max(1.0),
            height: 24.0,
            size: 14.0,
            line_height: 20.0,
            color: text.opacity(0.78 * opacity),
            align: TextAlign::Center,
            weight: TextWeight::Regular,
            family: None,
        });
        let track_width = (width - 48.0).clamp(1.0, 112.0).min(width.max(1.0));
        let track_x = (width - track_width) * 0.5;
        let phase = (loading.started.elapsed().as_millis() / 100) as usize % 9;
        for index in 0..3 {
            let distance = phase.abs_diff(index * 3).min(9 - phase.abs_diff(index * 3));
            let dot_opacity = if distance <= 1 { 0.82 } else { 0.20 };
            list.push(RoundedRectCommand {
                x: track_x + index as f32 * (track_width + 8.0) / 3.0,
                y: center_y + 4.0,
                width: (track_width - 16.0) / 3.0,
                height: 3.0,
                radius: 2.0,
                color: text.opacity(dot_opacity * opacity),
            });
        }
    }

    pub(in crate::osr::host) fn drive_loading(&mut self) -> Option<Instant> {
        let mut loading = self.loading?;
        let splash_at = loading.splash_at?;
        let now = Instant::now();
        if now < splash_at {
            return Some(splash_at);
        }
        if now >= loading.next_frame {
            if !self.presented {
                if self.render() {
                    self.present_rendered_surface("native_loading");
                }
            } else if let Some(window) = &self.window {
                window.request_redraw();
            }
            loading.next_frame = now + LOADING_ANIMATION_INTERVAL;
            self.loading = Some(loading);
        }
        Some(loading.next_frame)
    }
}
