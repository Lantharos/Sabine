use sabine_platform::KestrelColors;

use super::{Buttons, Field, Font, Paint, Scheme, Style, Weight, alpha, mix, rgb};

const FAMILY: &str = "Open Runde";

/// What Kestrel's colors are before it publishes them.
const DARK: KestrelColors = KestrelColors {
    primary: [0xf3, 0xf3, 0xef],
    on_primary: [0x18, 0x18, 0x17],
    error: [0xe0, 0xaa, 0xaa],
    surface_container_lowest: [0x0c, 0x0c, 0x0b],
    surface_container_high: [0x25, 0x25, 0x22],
    surface_container_highest: [0x30, 0x30, 0x2d],
    on_surface: [0xf3, 0xf3, 0xef],
    on_surface_variant: [0xc9, 0xc9, 0xc3],
    outline: [0x8f, 0x8f, 0x88],
};

const LIGHT: KestrelColors = KestrelColors {
    primary: [0x1b, 0x1b, 0x19],
    on_primary: [0xf7, 0xf7, 0xf4],
    error: [0xb4, 0x41, 0x3c],
    surface_container_lowest: [0xff, 0xff, 0xff],
    surface_container_high: [0xeb, 0xeb, 0xe7],
    surface_container_highest: [0xe1, 0xe1, 0xdc],
    on_surface: [0x1b, 0x1b, 0x19],
    on_surface_variant: [0x3e, 0x3e, 0x3a],
    outline: [0x75, 0x75, 0x6e],
};

/// Luft's dialogs, in Kestrel's colors.
pub(super) fn style(scheme: &Scheme) -> Style {
    let dark = scheme.dark;
    let colors = scheme.kestrel.unwrap_or(if dark { DARK } else { LIGHT });
    let ink = colors.on_surface;
    let fill = if dark {
        colors.surface_container_high
    } else {
        colors.surface_container_lowest
    };
    let (control, control_hovered) = if dark {
        (mix(fill, ink, 0.08), mix(fill, ink, 0.12))
    } else {
        (
            colors.surface_container_high,
            colors.surface_container_highest,
        )
    };
    let font = |size, line, weight| Font {
        family: FAMILY,
        size,
        line,
        weight,
    };
    Style {
        title: font(17.0, 22.0, Weight::Semibold),
        body: font(13.0, 21.0, Weight::Regular),
        mono: Font {
            family: "Maple Mono NF",
            size: 11.5,
            line: 18.0,
            weight: Weight::Regular,
        },
        text: rgb(ink),
        muted: rgb(colors.outline),
        smoke: [8, 8, 7, 115],
        fill: rgb(fill),
        edge: None,
        shadow: if dark {
            [0, 0, 0, 82]
        } else {
            [27, 27, 25, 36]
        },
        radius: 24.0,
        width: 420.0,
        padding: 22.0,
        top_padding: 22.0,
        centered: false,
        title_gap: 6.0,
        field_gap: 14.0,
        buttons_gap: 20.0,
        footer: None,
        buttons: Buttons {
            font: font(13.5, 18.0, Weight::Semibold),
            fill_row: false,
            default_first: false,
            height: 38.0,
            radius: 19.0,
            gap: 8.0,
            inset: 16.0,
            min_width: 0.0,
            normal: Paint {
                fill: rgb(control),
                hovered: rgb(control_hovered),
                pressed: rgb(mix(control_hovered, ink, 0.04)),
                text: rgb(ink),
                edge: None,
            },
            suggested: Paint {
                fill: rgb(colors.primary),
                hovered: rgb(mix(colors.primary, ink, 0.14)),
                pressed: rgb(mix(colors.primary, ink, 0.24)),
                text: rgb(colors.on_primary),
                edge: None,
            },
            destructive: Paint {
                fill: rgb(mix(fill, colors.error, 0.12)),
                hovered: rgb(mix(fill, colors.error, 0.18)),
                pressed: rgb(mix(fill, colors.error, 0.24)),
                text: rgb(colors.error),
                edge: None,
            },
            ring: rgb(colors.primary),
        },
        field: Field {
            height: 38.0,
            radius: 19.0,
            inset: 15.0,
            fill: rgb(control),
            edge: rgb(control),
            focused_edge: rgb(colors.primary),
            underline: false,
            text: rgb(ink),
            placeholder: rgb(colors.outline),
            selection: alpha(colors.primary, 0.3),
        },
        well: rgb(mix(fill, ink, 0.05)),
    }
}
