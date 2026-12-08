use super::{Buttons, Field, Font, Paint, Scheme, Style, Weight, alpha, mix, rgb};

const BREEZE_BLUE: [u8; 3] = [0x3d, 0xae, 0xe9];
const FAMILY: &str = "Noto Sans";

/// KDE Plasma's message boxes, in Breeze.
pub(super) fn style(scheme: &Scheme) -> Style {
    let accent = scheme.accent.unwrap_or(BREEZE_BLUE);
    let (ink, fill, button, edge, red) = if scheme.dark {
        (
            [0xfc, 0xfc, 0xfc],
            [0x20, 0x23, 0x26],
            [0x29, 0x2c, 0x30],
            [0x4d, 0x52, 0x57],
            [0xda, 0x44, 0x53],
        )
    } else {
        (
            [0x23, 0x26, 0x29],
            [0xef, 0xf0, 0xf1],
            [0xfc, 0xfc, 0xfc],
            [0xb5, 0xb7, 0xb9],
            [0xda, 0x44, 0x53],
        )
    };
    let normal = Paint {
        fill: rgb(button),
        hovered: rgb(button),
        pressed: rgb(mix(button, accent, 0.25)),
        text: rgb(ink),
        edge: Some(rgb(edge)),
    };
    let font = |size, line, weight| Font {
        family: FAMILY,
        size,
        line,
        weight,
    };
    Style {
        title: font(14.0, 20.0, Weight::Bold),
        body: font(13.5, 20.0, Weight::Regular),
        mono: Font {
            family: "Hack",
            size: 12.0,
            line: 18.0,
            weight: Weight::Regular,
        },
        text: rgb(ink),
        muted: alpha(ink, 0.7),
        smoke: [0, 0, 0, if scheme.dark { 90 } else { 51 }],
        fill: rgb(fill),
        edge: Some(rgb(mix(fill, edge, 0.6))),
        shadow: [0, 0, 0, if scheme.dark { 115 } else { 46 }],
        radius: 8.0,
        width: 420.0,
        padding: 18.0,
        top_padding: 18.0,
        centered: false,
        title_gap: 4.0,
        field_gap: 12.0,
        buttons_gap: 20.0,
        footer: None,
        buttons: Buttons {
            font: font(13.5, 20.0, Weight::Regular),
            fill_row: false,
            default_first: true,
            height: 30.0,
            radius: 4.0,
            gap: 6.0,
            inset: 14.0,
            min_width: 80.0,
            normal: Paint {
                hovered: rgb(mix(button, accent, 0.08)),
                edge: Some(rgb(edge)),
                ..normal
            },
            suggested: Paint {
                fill: rgb(mix(button, accent, 0.25)),
                hovered: rgb(mix(button, accent, 0.32)),
                pressed: rgb(mix(button, accent, 0.4)),
                text: rgb(ink),
                edge: Some(rgb(accent)),
            },
            destructive: Paint {
                text: rgb(red),
                ..normal
            },
            ring: rgb(accent),
        },
        field: Field {
            height: 30.0,
            radius: 4.0,
            inset: 8.0,
            fill: rgb(if scheme.dark {
                [0x14, 0x16, 0x18]
            } else {
                [0xff, 0xff, 0xff]
            }),
            edge: rgb(edge),
            focused_edge: rgb(accent),
            underline: false,
            text: rgb(ink),
            placeholder: alpha(ink, 0.5),
            selection: alpha(accent, 0.4),
        },
        well: rgb(if scheme.dark {
            [0x14, 0x16, 0x18]
        } else {
            [0xff, 0xff, 0xff]
        }),
    }
}
