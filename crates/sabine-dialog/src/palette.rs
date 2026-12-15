use sabine_platform::shell::EventLoopProxy;
use sabine_platform::shell::Window;

#[derive(Clone, Copy)]
pub(crate) struct Palette {
    pub(crate) background: u32,
    pub(crate) track: u32,
    pub(crate) text: u32,
    pub(crate) muted: u32,
    pub(crate) primary: u32,
}

const DARK: Palette = Palette {
    background: 0xFF_16_16_18,
    track: 0xFF_2A_2A_2E,
    text: 0xFF_F4_F4_F5,
    muted: 0xFF_A1_A1_AA,
    primary: 0xFF_E8_E8_EA,
};

const LIGHT: Palette = Palette {
    background: 0xFF_FA_FA_FA,
    track: 0xFF_E4_E4_E7,
    text: 0xFF_18_18_1B,
    muted: 0xFF_6B_6B_74,
    primary: 0xFF_1F_1F_23,
};

/// Follows the desktop's light or dark style, waking the window's event loop
/// when it changes so the window can paint itself again.
pub(crate) struct Theme {
    #[cfg(not(target_os = "macos"))]
    watcher: thermal_desktop::AppearanceWatcher,
}

impl Theme {
    #[cfg(not(target_os = "macos"))]
    pub(crate) fn follow(proxy: EventLoopProxy) -> Self {
        Self {
            watcher: thermal_desktop::AppearanceWatcher::start(move || proxy.wake_up()),
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn follow(_proxy: EventLoopProxy) -> Self {
        Self {}
    }

    pub(crate) fn palette(&self, window: &Window) -> Palette {
        #[cfg(not(target_os = "macos"))]
        let dark = self
            .watcher
            .appearance(window.theme() == Some(sabine_platform::shell::Theme::Dark))
            .dark;
        #[cfg(target_os = "macos")]
        let dark = window.theme() == Some(sabine_platform::shell::Theme::Dark);
        if dark { DARK } else { LIGHT }
    }

    /// The desktop's colors, for the dialogs drawn in its style.
    #[cfg(not(target_os = "macos"))]
    pub(crate) fn scheme(&self, window: &Window) -> crate::look::Scheme {
        let appearance = self
            .watcher
            .appearance(window.theme() == Some(sabine_platform::shell::Theme::Dark));
        crate::look::Scheme {
            dark: appearance.dark,
            accent: appearance.accent,
        }
    }
}
