use std::ops::Range;

use sabine_dialog::card::{CardLayout, Content, Part, Placement};
use sabine_dialog::look::Style;

use super::canvas::text_font;
use super::field::TextField;
use crate::MessageDialog;
use crate::osr::host::native::OsrNativeHost;
use crate::render::GpuRenderer;

/// Where a sheet's parts sit for one size of the window, and the part of
/// its field's text that fits the field.
pub(super) struct SheetLayout {
    /// The window's width, height and titlebar the sheet was laid out in.
    bounds: (f32, f32, f32),
    pub(super) card: CardLayout,
    /// Where each character of the field's text, as shown, starts.
    pub(super) offsets: Vec<(usize, f32)>,
    /// The bytes of the field's shown text that fit in the field.
    pub(super) view: Range<usize>,
    inset: f32,
}

pub(super) fn content(dialog: &MessageDialog) -> Content<'_> {
    Content {
        title: &dialog.title,
        message: &dialog.message,
        buttons: &dialog.buttons,
        default_button: dialog.default_button,
        destructive_button: dialog.destructive_button,
        field: dialog.input.is_some(),
        details: None,
    }
}

impl SheetLayout {
    fn new(
        dialog: &MessageDialog,
        field: Option<&TextField>,
        style: &Style,
        renderer: &mut GpuRenderer,
        bounds: (f32, f32, f32),
    ) -> Self {
        let (width, height, top) = bounds;
        let card = CardLayout::new(
            &content(dialog),
            style,
            renderer,
            Placement::Over { width, height, top },
        );
        let mut layout = Self {
            bounds,
            card,
            offsets: Vec::new(),
            view: 0..0,
            inset: style.field.inset,
        };
        if let Some(field) = field {
            layout.fit_field(field, style, renderer);
        }
        layout
    }

    /// Measures the field's text again and scrolls it so the caret shows.
    pub(super) fn fit_field(
        &mut self,
        field: &TextField,
        style: &Style,
        renderer: &mut GpuRenderer,
    ) {
        let Some(rect) = self.card.field else {
            return;
        };
        let shown = field.shown();
        self.offsets = renderer.measure_text_offsets(&shown, text_font(&style.body));
        let inner = rect.width - self.inset * 2.0;
        let caret = field.caret + field.preedit.len();
        let mut start = self.view.start.min(caret);
        while self.x_at(caret) - self.x_at(start) > inner {
            start = self.next_offset(start);
        }
        while let Some(previous) = self.previous_offset(start)
            && self.x_at(shown.len()) - self.x_at(previous) <= inner
        {
            start = previous;
        }
        let left = self.x_at(start);
        let end = self
            .offsets
            .iter()
            .filter(|(byte, x)| *byte >= start && x - left <= inner)
            .map(|(byte, _)| *byte)
            .next_back()
            .unwrap_or(start);
        self.view = start..end;
    }

    /// Where the character at `byte` of the field's shown text starts.
    pub(super) fn x_at(&self, byte: usize) -> f32 {
        self.offsets
            .iter()
            .rev()
            .find(|(start, _)| *start <= byte)
            .map_or(0.0, |(_, x)| *x)
    }

    /// The window position of `byte` of the field's shown text.
    pub(super) fn field_x(&self, byte: usize) -> f32 {
        self.card.field.map_or(0.0, |rect| {
            rect.x + self.inset + self.x_at(byte.clamp(self.view.start, self.view.end))
                - self.x_at(self.view.start)
        })
    }

    /// The character boundary of the field's text nearest a window position.
    pub(super) fn field_offset_at(&self, x: f32) -> usize {
        let target = x - self.field_x(self.view.start);
        let left = self.x_at(self.view.start);
        self.offsets
            .iter()
            .filter(|(byte, _)| self.view.contains(byte) || *byte == self.view.end)
            .min_by(|(_, a), (_, b)| {
                ((a - left) - target)
                    .abs()
                    .total_cmp(&((b - left) - target).abs())
            })
            .map_or(self.view.start, |(byte, _)| *byte)
    }

    pub(super) fn part_at(&self, x: f32, y: f32) -> Option<Part> {
        self.card.part_at(x, y)
    }

    fn next_offset(&self, byte: usize) -> usize {
        self.offsets
            .iter()
            .map(|(start, _)| *start)
            .find(|start| *start > byte)
            .unwrap_or(byte)
    }

    fn previous_offset(&self, byte: usize) -> Option<usize> {
        self.offsets
            .iter()
            .rev()
            .map(|(start, _)| *start)
            .find(|start| *start < byte)
    }
}

impl OsrNativeHost {
    /// Lays the open sheet out for the window's size, unless it already is.
    pub(in crate::osr::host) fn lay_out_sheet(&mut self) {
        let style = self.dialog_style();
        let bounds = (
            self.logical_width(),
            self.logical_height(),
            self.titlebar_height(),
        );
        let (Some(open), Some(renderer)) = (self.sheets.open.as_mut(), self.renderer.as_mut())
        else {
            return;
        };
        if open
            .layout
            .as_ref()
            .is_some_and(|layout| layout.bounds == bounds)
        {
            return;
        }
        let view = open.layout.take().map(|layout| layout.view);
        let mut layout =
            SheetLayout::new(&open.dialog, open.field.as_ref(), &style, renderer, bounds);
        if let (Some(view), Some(field)) = (view, open.field.as_ref()) {
            layout.view = view;
            layout.fit_field(field, &style, renderer);
        }
        open.layout = Some(layout);
        self.place_sheet_ime();
    }

    /// Measures the field after an edit and keeps its caret in sight.
    pub(super) fn refit_sheet_field(&mut self) {
        let style = self.dialog_style();
        let (Some(open), Some(renderer)) = (self.sheets.open.as_mut(), self.renderer.as_mut())
        else {
            return;
        };
        if let (Some(layout), Some(field)) = (open.layout.as_mut(), open.field.as_ref()) {
            layout.fit_field(field, &style, renderer);
        }
        self.place_sheet_ime();
        self.request_sheet_redraw();
    }

    /// Lends the input method to the field, where its caret is.
    fn place_sheet_ime(&mut self) {
        let Some(open) = self.sheets.open.as_mut() else {
            return;
        };
        let (Some(layout), Some(field)) = (open.layout.as_ref(), open.field.as_ref()) else {
            return;
        };
        let Some(rect) = layout.card.field else {
            return;
        };
        let area = (
            layout.field_x(field.caret),
            rect.y + 4.0,
            1.0,
            rect.height - 8.0,
        );
        let lent = std::mem::replace(&mut open.ime_lent, true);
        self.lend_ime(area, lent);
    }
}
