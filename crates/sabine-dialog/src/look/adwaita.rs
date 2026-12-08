use super::{Buttons, Field, Font, Paint, Scheme, Style, Weight, alpha, mix, readable_on, rgb};

const GNOME_BLUE: [u8; 3] = [0x35, 0x84, 0xe4];
const FAMILY: &str = "Adwaita Sans";

/// GNOME's alert dialog, which other desktops without a look of their own
/// share.
pub(super) fn style(scheme: &Scheme) -> Style {
    let accent = scheme.accent.unwrap_or(GNOME_BLUE);
    let (ink, fill, red) = if scheme.dark {
        ([255, 255, 255], [0x36, 0x36, 0x3a], [0xff, 0x93, 0x8c])
    } else {
        ([0x2e, 0x2e, 0x32], [0xff, 0xff, 0xff], [0xc0, 0x1c, 0x28])
    };
    let control = mix(fill, ink, 0.1);
    let font = |size, line, weight| Font {
        family: FAMILY,
        size,
        line,
        weight,
    };
    Style {
        title: font(20.0, 26.0, Weight::Bold),
        body: font(15.0, 21.0, Weight::Regular),
        mono: Font {
            family: "Adwaita Mono",
            size: 12.0,
            line: 18.0,
            weight: Weight::Regular,
        },
        text: rgb(ink),
        muted: alpha(ink, 0.8),
        smoke: [0, 0, 0, if scheme.dark { 90 } else { 51 }],
        fill: rgb(fill),
        edge: Some([0, 0, 0, if scheme.dark { 77 } else { 23 }]),
        shadow: [0, 0, 0, if scheme.dark { 115 } else { 46 }],
        radius: 18.0,
        width: 340.0,
        padding: 24.0,
        top_padding: 32.0,
        centered: true,
        title_gap: 10.0,
        field_gap: 18.0,
        buttons_gap: 26.0,
        footer: None,
        buttons: Buttons {
            font: font(15.0, 20.0, Weight::Bold),
            fill_row: true,
            default_first: false,
            height: 42.0,
            radius: 12.0,
            gap: 12.0,
            inset: 16.0,
            min_width: 0.0,
            normal: Paint {
                fill: rgb(control),
                hovered: rgb(mix(fill, ink, 0.15)),
                pressed: rgb(mix(fill, ink, 0.3)),
                text: rgb(ink),
                edge: None,
            },
            suggested: Paint {
                fill: rgb(accent),
                hovered: rgb(mix(accent, [255, 255, 255], 0.1)),
                pressed: rgb(mix(accent, [0, 0, 0], 0.2)),
                text: rgb(readable_on(accent)),
                edge: None,
            },
            destructive: Paint {
                fill: rgb(mix(fill, red, 0.12)),
                hovered: rgb(mix(fill, red, 0.18)),
                pressed: rgb(mix(fill, red, 0.26)),
                text: rgb(red),
                edge: None,
            },
            ring: alpha(accent, 0.5),
        },
        field: Field {
            height: 38.0,
            radius: 8.0,
            inset: 10.0,
            fill: rgb(control),
            edge: rgb(control),
            focused_edge: alpha(accent, 0.5),
            underline: false,
            text: rgb(ink),
            placeholder: alpha(ink, 0.5),
            selection: alpha(accent, 0.3),
        },
        well: alpha([0, 0, 0], if scheme.dark { 0.2 } else { 0.06 }),
    }
}
