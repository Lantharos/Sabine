//! How dialogs look on each desktop: Windows 11's content dialogs, Luft's,
//! GNOME's alert dialogs and KDE's message boxes.

#[cfg(target_os = "linux")]
mod adwaita;
#[cfg(target_os = "linux")]
mod breeze;
#[cfg(target_os = "windows")]
mod fluent;
#[cfg(target_os = "linux")]
mod luft;

/// A color as red, green, blue and alpha.
pub type Rgba = [u8; 4];

/// The desktop whose dialogs Sabine's look like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    #[cfg(target_os = "windows")]
    Fluent,
    #[cfg(target_os = "linux")]
    Luft,
    #[cfg(target_os = "linux")]
    Adwaita,
    #[cfg(target_os = "linux")]
    Breeze,
}

impl Look {
    #[cfg(target_os = "windows")]
    pub fn current() -> Self {
        Self::Fluent
    }

    /// Luft's on Kestrel, KDE's on Plasma, and GNOME's everywhere else.
    #[cfg(target_os = "linux")]
    pub fn current() -> Self {
        let desktops = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        desktops
            .split(':')
            .find_map(|desktop| match desktop.to_ascii_lowercase().as_str() {
                "kestrel" => Some(Self::Luft),
                "kde" => Some(Self::Breeze),
                "gnome" => Some(Self::Adwaita),
                _ => None,
            })
            .unwrap_or(Self::Adwaita)
    }

    pub fn style(self, scheme: &Scheme) -> Style {
        match self {
            #[cfg(target_os = "windows")]
            Self::Fluent => fluent::style(scheme),
            #[cfg(target_os = "linux")]
            Self::Luft => luft::style(scheme),
            #[cfg(target_os = "linux")]
            Self::Adwaita => adwaita::style(scheme),
            #[cfg(target_os = "linux")]
            Self::Breeze => breeze::style(scheme),
        }
    }

    /// Whether the window's frame is the dialog itself, with no title bar.
    pub fn frameless(self) -> bool {
        #[cfg(target_os = "linux")]
        return self == Self::Luft;
        #[cfg(target_os = "windows")]
        false
    }
}

/// The desktop's light or dark preference and colors.
#[derive(Clone, Copy, Debug)]
pub struct Scheme {
    pub dark: bool,
    pub accent: Option<[u8; 3]>,
    #[cfg(target_os = "linux")]
    pub kestrel: Option<sabine_platform::KestrelColors>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Semibold,
    Bold,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Font {
    pub family: &'static str,
    pub size: f32,
    pub line: f32,
    pub weight: Weight,
}

/// How a button looks at rest, under the pointer and pressed.
#[derive(Clone, Copy, Debug)]
pub struct Paint {
    pub fill: Rgba,
    pub hovered: Rgba,
    pub pressed: Rgba,
    pub text: Rgba,
    pub edge: Option<Rgba>,
}

#[derive(Clone, Copy, Debug)]
pub struct Buttons {
    pub font: Font,
    /// Whether the buttons share the row's width, rather than sitting at its
    /// end at their own widths.
    pub fill_row: bool,
    /// Whether the default button comes first, as on Windows and KDE.
    pub default_first: bool,
    pub height: f32,
    pub radius: f32,
    pub gap: f32,
    pub inset: f32,
    pub min_width: f32,
    pub normal: Paint,
    pub suggested: Paint,
    pub destructive: Paint,
    pub ring: Rgba,
}

#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub height: f32,
    pub radius: f32,
    pub inset: f32,
    pub fill: Rgba,
    pub edge: Rgba,
    pub focused_edge: Rgba,
    /// Whether focus shows as a line under the field rather than around it.
    pub underline: bool,
    pub text: Rgba,
    pub placeholder: Rgba,
    pub selection: Rgba,
}

/// The strip the buttons sit in, set apart from the message.
#[derive(Clone, Copy, Debug)]
pub struct Footer {
    pub fill: Rgba,
    pub divider: Rgba,
}

#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub title: Font,
    pub body: Font,
    pub mono: Font,
    pub text: Rgba,
    pub muted: Rgba,
    /// What dims the page behind a dialog shown over it.
    pub smoke: Rgba,
    pub fill: Rgba,
    pub edge: Option<Rgba>,
    pub shadow: Rgba,
    pub radius: f32,
    pub width: f32,
    pub padding: f32,
    pub top_padding: f32,
    pub centered: bool,
    pub title_gap: f32,
    pub field_gap: f32,
    /// The space between the message and the buttons, without a footer.
    pub buttons_gap: f32,
    pub footer: Option<Footer>,
    pub buttons: Buttons,
    pub field: Field,
    /// The fill of the details a notice can show.
    pub well: Rgba,
}

pub(crate) fn rgb([red, green, blue]: [u8; 3]) -> Rgba {
    [red, green, blue, 255]
}

pub(crate) fn alpha([red, green, blue]: [u8; 3], opacity: f32) -> Rgba {
    [red, green, blue, (opacity * 255.0).round() as u8]
}

/// `over` laid on `under` at `opacity`, as one opaque color.
pub(crate) fn mix(under: [u8; 3], over: [u8; 3], opacity: f32) -> [u8; 3] {
    std::array::from_fn(|channel| {
        let (under, over) = (f32::from(under[channel]), f32::from(over[channel]));
        (under + (over - under) * opacity).round() as u8
    })
}

/// White or near black, whichever reads better on `fill`.
#[cfg(target_os = "linux")]
pub(crate) fn readable_on([red, green, blue]: [u8; 3]) -> [u8; 3] {
    let luma = 0.2126 * f32::from(red) + 0.7152 * f32::from(green) + 0.0722 * f32::from(blue);
    if luma > 160.0 {
        [20, 20, 22]
    } else {
        [255, 255, 255]
    }
}
