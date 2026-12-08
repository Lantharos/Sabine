use std::sync::Arc;

use sabine_dialog::card::{self, Interaction, Part, Rect};
use sabine_dialog::look::Style;

use super::OpenSheet;
use super::canvas::{color, text_font};
use super::layout::{SheetLayout, content};
use crate::osr::host::native::OsrNativeHost;
use crate::render::{DisplayList, RectCommand, TextAlign, TextCommand};

const CARET_INSET: f32 = 7.0;
const DETAILS_INSET: f32 = 12.0;

impl OsrNativeHost {
    pub(in crate::osr::host) fn draw_sheet(&self, list: &mut DisplayList) {
        let Some(open) = &self.sheets.open else {
            return;
        };
        let Some(layout) = &open.layout else {
            return;
        };
        let style = self.dialog_style();
        let interaction = Interaction {
            hovered: open.hovered,
            pressed: open.pressed,
            focus: Some(open.focus),
            focus_visible: open.focus_visible,
        };
        card::paint(list, &style, &content(open), &layout.card, &interaction);
        draw_details(list, open, layout, &style);
        draw_field(list, open, layout, &style);
    }
}

/// The details' text in their well, as much of it as fits.
fn draw_details(list: &mut DisplayList, open: &OpenSheet, layout: &SheetLayout, style: &Style) {
    let (Some(rect), Some(details)) = (layout.card.details, &open.alert.details) else {
        return;
    };
    let font = text_font(&style.mono);
    list.push(TextCommand {
        text: Arc::from(details.as_str()),
        x: rect.x + DETAILS_INSET,
        y: rect.y + DETAILS_INSET * 0.75,
        width: rect.width - DETAILS_INSET * 2.0,
        height: rect.height - DETAILS_INSET * 1.5,
        size: font.size,
        line_height: style.mono.line,
        color: color(style.text),
        align: TextAlign::Left,
        weight: font.weight,
        family: font.family,
    });
}

fn draw_field(list: &mut DisplayList, open: &OpenSheet, layout: &SheetLayout, style: &Style) {
    let (Some(field), Some(rect)) = (&open.field, layout.card.field) else {
        return;
    };
    let colors = &style.field;
    let font = &style.body;
    let focused = open.focus == Part::Field;
    let line = Rect {
        x: rect.x + colors.inset,
        y: rect.y + (rect.height - font.line) * 0.5,
        width: rect.width - colors.inset * 2.0,
        height: font.line,
    };
    let shown = field.shown();
    if shown.is_empty() {
        let placeholder = open
            .alert
            .field
            .as_ref()
            .map_or("", |field| field.placeholder.as_str());
        list.push(text(placeholder, line, style, colors.placeholder));
    }
    let selection = field.selection();
    if focused && !selection.is_empty() {
        let (start, end) = (
            layout.field_x(selection.start),
            layout.field_x(selection.end),
        );
        list.push(RectCommand {
            x: start,
            y: rect.y + CARET_INSET - 1.0,
            width: end - start,
            height: rect.height - (CARET_INSET - 1.0) * 2.0,
            color: color(colors.selection),
        });
    }
    list.push(text(
        &shown[layout.view.clone()],
        Rect {
            width: line.width + 2.0,
            ..line
        },
        style,
        colors.text,
    ));
    if !field.preedit.is_empty() {
        let (start, end) = (
            layout.field_x(field.caret),
            layout.field_x(field.caret + field.preedit.len()),
        );
        list.push(RectCommand {
            x: start,
            y: line.y + line.height - 2.0,
            width: end - start,
            height: 1.0,
            color: color(colors.text),
        });
    }
    if focused && selection.is_empty() {
        list.push(RectCommand {
            x: layout.field_x(field.caret + field.preedit.len()).round(),
            y: rect.y + CARET_INSET,
            width: 1.0,
            height: rect.height - CARET_INSET * 2.0,
            color: color(colors.text),
        });
    }
}

fn text(content: &str, rect: Rect, style: &Style, fill: [u8; 4]) -> TextCommand {
    let font = text_font(&style.body);
    TextCommand {
        text: Arc::from(content),
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
        size: font.size,
        line_height: style.body.line,
        color: color(fill),
        align: TextAlign::Left,
        weight: font.weight,
        family: font.family,
    }
}
