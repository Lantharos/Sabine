use std::sync::Arc;

use sabine_dialog::card::{Canvas, Measure, Rect};
use sabine_dialog::look::{Font, Look, Rgba, Scheme, Style, Weight};

use crate::osr::host::native::OsrNativeHost;
use crate::render::{
    DisplayList, GpuRenderer, LineCommand, RectCommand, RoundedRectCommand, TextAlign, TextCommand,
    TextFont, TextWeight,
};
use crate::window::style::Color;

impl OsrNativeHost {
    /// How the desktop's dialogs look, in its current colors.
    pub(super) fn dialog_style(&self) -> Style {
        let appearance = self.appearance();
        let dark = appearance.is_none_or(|appearance| appearance.dark);
        Look::current().style(&Scheme {
            dark,
            accent: appearance.and_then(|appearance| appearance.accent),
            #[cfg(target_os = "linux")]
            kestrel: self.appearance.kestrel(dark),
        })
    }
}

pub(super) fn text_font(font: &Font) -> TextFont {
    TextFont {
        family: Some(font.family),
        size: font.size,
        weight: match font.weight {
            Weight::Regular => TextWeight::Regular,
            Weight::Semibold => TextWeight::Semibold,
            Weight::Bold => TextWeight::Bold,
        },
    }
}

pub(super) fn color([red, green, blue, alpha]: Rgba) -> Color {
    Color::rgba8(red, green, blue, alpha)
}

impl Measure for GpuRenderer {
    fn width(&mut self, text: &str, font: &Font) -> f32 {
        self.measure_text(text, text_font(font))
    }

    fn height(&mut self, text: &str, font: &Font, width: f32) -> f32 {
        self.measure_text_height(text, text_font(font), font.line, width)
    }
}

impl Canvas for DisplayList {
    fn rect(&mut self, rect: Rect, radius: f32, fill: Rgba) {
        if radius > 0.0 {
            self.push(RoundedRectCommand {
                x: rect.x,
                y: rect.y,
                width: rect.width,
                height: rect.height,
                radius,
                color: color(fill),
            });
        } else {
            self.push(RectCommand {
                x: rect.x,
                y: rect.y,
                width: rect.width,
                height: rect.height,
                color: color(fill),
            });
        }
    }

    fn line(&mut self, from: [f32; 2], to: [f32; 2], width: f32, fill: Rgba) {
        self.push(LineCommand {
            from,
            to,
            width,
            color: color(fill),
        });
    }

    fn text(&mut self, rect: Rect, text: &str, font: &Font, fill: Rgba, centered: bool) {
        let font_shown = text_font(font);
        self.push(TextCommand {
            text: Arc::from(text),
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: rect.height,
            size: font.size,
            line_height: font.line,
            color: color(fill),
            align: if centered {
                TextAlign::Center
            } else {
                TextAlign::Left
            },
            weight: font_shown.weight,
            family: font_shown.family,
        });
    }
}
