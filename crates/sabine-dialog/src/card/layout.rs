use super::{Content, Measure, Part, Rect};
use crate::look::Style;

/// The room between a card shown over a page and the window's edges.
const EDGE_MARGIN: f32 = 16.0;
const DETAILS_GAP: f32 = 8.0;

/// Where a card shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Placement {
    /// Over a window's page, below its titlebar.
    Over { width: f32, height: f32, top: f32 },
    /// As a window of its own, as wide as `width`, as tall as it needs.
    Window { width: f32 },
}

/// Where a card's parts sit.
#[derive(Clone, Debug, PartialEq)]
pub struct CardLayout {
    pub placement: Placement,
    /// The page a card shown over it dims.
    pub page: Option<Rect>,
    pub panel: Rect,
    pub footer: Option<Rect>,
    pub title: Option<Rect>,
    pub message: Option<Rect>,
    pub field: Option<Rect>,
    pub details_switch: Option<Rect>,
    pub details: Option<Rect>,
    /// Each button's place, by its index in the content.
    pub buttons: Vec<Rect>,
}

impl CardLayout {
    pub fn new(
        content: &Content,
        style: &Style,
        measure: &mut impl Measure,
        placement: Placement,
    ) -> Self {
        let buttons = &style.buttons;
        let widths = content
            .buttons
            .iter()
            .map(|label| {
                (measure.width(label, &buttons.font) + buttons.inset * 2.0)
                    .ceil()
                    .max(buttons.min_width)
            })
            .collect::<Vec<_>>();
        let row = widths.iter().sum::<f32>() + buttons.gap * widths.len().saturating_sub(1) as f32;
        let panel_width = match placement {
            Placement::Over { width, .. } => style
                .width
                .max(row + style.padding * 2.0)
                .min(width - EDGE_MARGIN * 2.0)
                .max(1.0),
            Placement::Window { width } => width,
        };
        let text_width = (panel_width - style.padding * 2.0).max(1.0);
        let mut cursor = style.top_padding;
        let mut block = |text: &str, font, gap: f32| {
            if text.is_empty() {
                return None;
            }
            if cursor > style.top_padding {
                cursor += gap;
            }
            let height = measure.height(text, font, text_width);
            let rect = Rect {
                x: style.padding,
                y: cursor,
                width: text_width,
                height,
            };
            cursor += height;
            Some(rect)
        };
        let title = block(content.title, &style.title, 0.0);
        let mut message = block(content.message, &style.body, style.title_gap);
        let mut below = |height: f32, gap: f32| {
            cursor += gap;
            let rect = Rect {
                x: style.padding,
                y: cursor,
                width: text_width,
                height,
            };
            cursor += height;
            rect
        };
        let field = content
            .field
            .then(|| below(style.field.height, style.field_gap));
        let details_switch = content
            .details
            .map(|_| below(style.body.line, style.field_gap));
        let details = content
            .details
            .and_then(|(_, height)| height)
            .map(|height| below(height, DETAILS_GAP));
        let details_switch = details_switch
            .zip(content.details)
            .map(|(rect, (label, _))| Rect {
                width: (measure
                    .width(&details_label(label, false), &style.body)
                    .ceil())
                .min(rect.width),
                ..rect
            });
        let buttons_top = match style.footer {
            Some(_) => cursor + style.padding * 2.0,
            None => cursor + style.buttons_gap,
        };
        let mut panel_height = buttons_top + buttons.height + style.padding;
        if let (Placement::Over { height, top, .. }, Some(rect)) = (placement, message.as_mut()) {
            let overflow = panel_height - (height - top - EDGE_MARGIN * 2.0).max(1.0);
            if overflow > 0.0 {
                let kept = (rect.height - overflow).max(style.body.line);
                panel_height -= rect.height - kept;
                rect.height = kept;
            }
        }
        let origin = match placement {
            Placement::Over { width, height, top } => (
                ((width - panel_width) * 0.5).max(0.0),
                top + ((height - top - panel_height) * 0.38).max(EDGE_MARGIN),
            ),
            Placement::Window { .. } => (0.0, 0.0),
        };
        let place = |rect: Rect| Rect {
            x: rect.x + origin.0,
            y: rect.y + origin.1,
            ..rect
        };
        let shift = panel_height - (buttons_top + buttons.height + style.padding);
        let moved = |rect: Rect| {
            place(Rect {
                y: rect.y + shift.min(0.0),
                ..rect
            })
        };
        let panel = Rect {
            x: origin.0,
            y: origin.1,
            width: panel_width,
            height: panel_height,
        };
        let buttons_y = panel.bottom() - style.padding - buttons.height;
        let footer = style.footer.map(|_| Rect {
            x: panel.x,
            y: buttons_y - style.padding,
            width: panel_width,
            height: buttons.height + style.padding * 2.0,
        });
        let mut order = (0..widths.len()).collect::<Vec<_>>();
        if buttons.default_first {
            order.reverse();
        }
        let mut placed = vec![Rect::default(); widths.len()];
        let shared = (text_width - buttons.gap * order.len().saturating_sub(1) as f32)
            / order.len().max(1) as f32;
        let mut x = if buttons.fill_row {
            panel.x + style.padding
        } else {
            panel.x + panel_width - style.padding - row.min(text_width)
        };
        for index in order {
            let width = if buttons.fill_row {
                shared
            } else {
                widths[index]
            };
            placed[index] = Rect {
                x,
                y: buttons_y,
                width,
                height: buttons.height,
            };
            x += width + buttons.gap;
        }
        Self {
            placement,
            page: match placement {
                Placement::Over { width, height, top } => Some(Rect {
                    x: 0.0,
                    y: top,
                    width,
                    height: height - top,
                }),
                Placement::Window { .. } => None,
            },
            panel,
            footer,
            title: title.map(place),
            message: message.map(place),
            field: field.map(moved),
            details_switch: details_switch.map(moved),
            details: details.map(moved),
            buttons: placed,
        }
    }

    /// How tall a card shown as a window of its own is.
    pub fn height(&self) -> f32 {
        self.panel.height
    }

    pub fn part_at(&self, x: f32, y: f32) -> Option<Part> {
        if self.field.is_some_and(|field| field.contains(x, y)) {
            return Some(Part::Field);
        }
        if self
            .details_switch
            .is_some_and(|switch| switch.contains(x, y))
        {
            return Some(Part::Details);
        }
        self.buttons
            .iter()
            .position(|button| button.contains(x, y))
            .map(Part::Button)
    }
}

/// The switch that shows a notice's details, with an arrow for whether they
/// show.
pub fn details_label(label: &str, open: bool) -> String {
    format!("{} {label}", if open { "▾" } else { "▸" })
}
