use super::layout::details_label;
use super::{Canvas, CardLayout, Content, Interaction, Part, Rect};
use crate::look::{Paint, Rgba, Style};

/// How far the shadow under a card shown over a page reaches, in steps that
/// each darken a little more of it.
const SHADOW_REACH: f32 = 20.0;
const SHADOW_STEPS: u16 = 16;
const RING: f32 = 2.0;

/// Draws a card. A field's text, caret and selection are left to whoever
/// edits it.
pub fn paint(
    canvas: &mut impl Canvas,
    style: &Style,
    content: &Content,
    layout: &CardLayout,
    interaction: &Interaction,
) {
    let panel = layout.panel;
    let radius = if layout.page.is_some() {
        style.radius
    } else {
        0.0
    };
    if let Some(page) = layout.page {
        canvas.rect(page, 0.0, style.smoke);
        let share = 1.2 / f32::from(SHADOW_STEPS);
        for step in (1..=SHADOW_STEPS).rev() {
            let spread = SHADOW_REACH * f32::from(step) / f32::from(SHADOW_STEPS);
            let shadow = Rect {
                x: panel.x - spread * 0.6,
                y: panel.y + spread * 0.2,
                width: panel.width + spread * 1.2,
                height: panel.height + spread * 0.8,
            };
            canvas.rect(shadow, radius + spread * 0.6, faded(style.shadow, share));
        }
        if let Some(edge) = style.edge {
            canvas.rect(panel.outset(1.0), radius + 1.0, edge);
        }
    }
    canvas.rect(panel, radius, style.fill);
    if let (Some(footer), Some(colors)) = (layout.footer, style.footer) {
        canvas.rect(footer, radius, colors.fill);
        canvas.rect(
            Rect {
                height: radius,
                ..footer
            },
            0.0,
            colors.fill,
        );
        canvas.rect(
            Rect {
                height: 1.0,
                ..footer
            },
            0.0,
            colors.divider,
        );
    }
    if let Some(rect) = layout.title {
        canvas.text(
            rect,
            content.title,
            &style.title,
            style.text,
            style.centered,
        );
    }
    if let Some(rect) = layout.message {
        canvas.text(
            rect,
            content.message,
            &style.body,
            style.muted,
            style.centered,
        );
    }
    if let Some(rect) = layout.field {
        field(canvas, style, rect, interaction.focus == Some(Part::Field));
    }
    if let (Some(rect), Some((label, height))) = (layout.details_switch, content.details) {
        let color = if interaction.hovered == Some(Part::Details) {
            style.text
        } else {
            style.muted
        };
        let label = details_label(label, height.is_some());
        canvas.text(rect, &label, &style.body, color, false);
        if interaction.focus_visible && interaction.focus == Some(Part::Details) {
            canvas.rect(
                Rect {
                    y: rect.bottom(),
                    height: 1.0,
                    ..rect
                },
                0.0,
                style.buttons.ring,
            );
        }
    }
    if let Some(rect) = layout.details {
        canvas.rect(rect, style.radius.min(12.0), style.well);
    }
    for (index, rect) in layout.buttons.iter().copied().enumerate() {
        let paint = if content.destructive_button == Some(index) {
            &style.buttons.destructive
        } else if index == content.default_button {
            &style.buttons.suggested
        } else {
            &style.buttons.normal
        };
        let part = Some(Part::Button(index));
        let state = ButtonState {
            hovered: interaction.hovered == part,
            pressed: interaction.pressed == part && interaction.hovered == part,
            focused: interaction.focus_visible && interaction.focus == part,
        };
        button(canvas, style, rect, &content.buttons[index], paint, state);
    }
}

#[derive(Clone, Copy)]
struct ButtonState {
    hovered: bool,
    pressed: bool,
    focused: bool,
}

fn button(
    canvas: &mut impl Canvas,
    style: &Style,
    rect: Rect,
    label: &str,
    paint: &Paint,
    state: ButtonState,
) {
    let buttons = &style.buttons;
    let radius = buttons.radius;
    if state.focused {
        canvas.rect(rect.outset(RING * 2.0), radius + RING * 2.0, buttons.ring);
        canvas.rect(rect.outset(RING), radius + RING, style.fill);
    }
    if let Some(edge) = paint.edge {
        canvas.rect(rect.outset(1.0), radius + 1.0, edge);
    }
    let fill = if state.pressed {
        paint.pressed
    } else if state.hovered {
        paint.hovered
    } else {
        paint.fill
    };
    canvas.rect(rect, radius, fill);
    let line = buttons.font.line;
    let text = Rect {
        x: rect.x + 4.0,
        y: rect.y + (rect.height - line) * 0.5,
        width: rect.width - 8.0,
        height: line,
    };
    canvas.text(text, label, &buttons.font, paint.text, true);
}

fn field(canvas: &mut impl Canvas, style: &Style, rect: Rect, focused: bool) {
    let field = &style.field;
    let radius = field.radius;
    if field.underline {
        canvas.rect(rect.outset(1.0), radius + 1.0, field.edge);
        canvas.rect(rect, radius, field.fill);
        if focused {
            canvas.rect(
                Rect {
                    y: rect.bottom() - 2.0,
                    height: 2.0,
                    ..rect
                },
                0.0,
                field.focused_edge,
            );
        }
        return;
    }
    let (edge, width) = if focused {
        (field.focused_edge, 1.5)
    } else {
        (field.edge, 1.0)
    };
    canvas.rect(rect.outset(width), radius + width, edge);
    canvas.rect(rect, radius, field.fill);
}

fn faded([red, green, blue, alpha]: Rgba, share: f32) -> Rgba {
    [red, green, blue, (f32::from(alpha) * share).round() as u8]
}
