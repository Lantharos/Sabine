use super::{Buttons, Field, Font, Footer, Paint, Scheme, Style, Weight, alpha, mix, rgb};

const WINDOWS_BLUE: [u8; 3] = [0x00, 0x78, 0xd4];
const TEXT: &str = "Segoe UI Variable Text";
const DISPLAY: &str = "Segoe UI Variable Display";

/// Windows 11's content dialog.
pub(super) fn style(scheme: &Scheme) -> Style {
    let accent = scheme.accent.unwrap_or(WINDOWS_BLUE);
    let (ink, fill, footer, accent, on_accent) = if scheme.dark {
        (
            [255, 255, 255],
            [0x2b, 0x2b, 0x2b],
            [0x20, 0x20, 0x20],
            mix(accent, [255, 255, 255], 0.55),
            [0, 0, 0],
        )
    } else {
        (
            [0x1a, 0x1a, 0x1a],
            [255, 255, 255],
            [0xf3, 0xf3, 0xf3],
            mix(accent, [0, 0, 0], 0.2),
            [255, 255, 255],
        )
    };
    let tint = |opacity: f32| alpha(ink, opacity);
    let solid = |under: [u8; 3], opacity: f32| rgb(mix(under, ink, opacity));
    let base = if scheme.dark {
        footer
    } else {
        [0xfb, 0xfb, 0xfb]
    };
    let button = |rest: f32, hover: f32, press: f32| Paint {
        fill: solid(base, rest),
        hovered: solid(base, hover),
        pressed: solid(base, press),
        text: rgb(ink),
        edge: Some(solid(base, rest + 0.07)),
    };
    let suggested = Paint {
        fill: rgb(accent),
        hovered: rgb(mix(accent, footer, 0.1)),
        pressed: rgb(mix(accent, footer, 0.2)),
        text: rgb(on_accent),
        edge: None,
    };
    let font = |family, size, line, weight| Font {
        family,
        size,
        line,
        weight,
    };
    Style {
        title: font(DISPLAY, 20.0, 28.0, Weight::Semibold),
        body: font(TEXT, 14.0, 20.0, Weight::Regular),
        mono: font("Cascadia Mono", 12.0, 18.0, Weight::Regular),
        text: rgb(ink),
        muted: tint(0.78),
        smoke: [0, 0, 0, 77],
        fill: rgb(fill),
        edge: Some([117, 117, 117, 102]),
        shadow: [0, 0, 0, if scheme.dark { 94 } else { 46 }],
        radius: 8.0,
        width: 400.0,
        padding: 24.0,
        top_padding: 24.0,
        centered: false,
        title_gap: 12.0,
        field_gap: 16.0,
        buttons_gap: 24.0,
        footer: Some(Footer {
            fill: rgb(footer),
            divider: tint(if scheme.dark { 0.08 } else { 0.06 }),
        }),
        buttons: Buttons {
            font: font(TEXT, 14.0, 20.0, Weight::Regular),
            fill_row: true,
            default_first: true,
            height: 32.0,
            radius: 4.0,
            gap: 8.0,
            inset: 12.0,
            min_width: 0.0,
            normal: if scheme.dark {
                button(0.06, 0.08, 0.03)
            } else {
                button(0.0, 0.03, 0.06)
            },
            suggested,
            destructive: suggested,
            ring: rgb(ink),
        },
        field: Field {
            height: 32.0,
            radius: 4.0,
            inset: 11.0,
            fill: solid(fill, if scheme.dark { 0.06 } else { 0.0 }),
            edge: solid(fill, if scheme.dark { 0.13 } else { 0.12 }),
            focused_edge: rgb(accent),
            underline: true,
            text: rgb(ink),
            placeholder: tint(0.6),
            selection: alpha(accent, 0.45),
        },
        well: solid(fill, if scheme.dark { 0.04 } else { 0.03 }),
    }
}
