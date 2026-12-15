use ::winit::icon::{Icon, RgbaIcon};
use ::winit::window::{WindowAttributes as WinitAttributes, WindowLevel as WinitLevel};

use crate::shell::{WindowAttributes, WindowIcon, WindowLevel};

pub(super) fn winit_attributes(attributes: WindowAttributes) -> WinitAttributes {
    let mut winit = WinitAttributes::default()
        .with_title(attributes.title)
        .with_maximized(attributes.maximized)
        .with_resizable(attributes.resizable)
        .with_decorations(attributes.decorations)
        .with_visible(attributes.visible)
        .with_active(attributes.active)
        .with_transparent(attributes.transparent)
        .with_window_level(match attributes.window_level {
            WindowLevel::Normal => WinitLevel::Normal,
            WindowLevel::AlwaysOnTop => WinitLevel::AlwaysOnTop,
        })
        .with_window_icon(attributes.icon.and_then(icon));
    if let Some(size) = attributes.surface_size {
        winit = winit.with_surface_size(size);
    }
    if let Some(size) = attributes.min_surface_size {
        winit = winit.with_min_surface_size(size);
    }
    if let Some(size) = attributes.max_surface_size {
        winit = winit.with_max_surface_size(size);
    }
    if let Some(position) = attributes.position {
        winit = winit.with_position(position);
    }
    #[cfg(target_os = "linux")]
    {
        use ::winit::platform::wayland::{OverlayPlacement, WindowAttributesWayland};
        let mut wayland = WindowAttributesWayland::default();
        if let Some(app_id) = attributes.app_id {
            wayland = wayland.with_name(app_id.clone(), app_id);
        }
        if let Some(token) = attributes.activation_token {
            wayland =
                wayland.with_activation_token(::winit::window::ActivationToken::from_raw(token.0));
        }
        if let Some(tag) = attributes.tag {
            wayland = wayland.with_tag(tag);
        }
        if let Some(overlay) = attributes.overlay {
            wayland = wayland.with_overlay(OverlayPlacement {
                anchor: super::convert::winit_anchor(overlay.anchor),
                margin: overlay.margin,
            });
        }
        winit = winit.with_platform_attributes(Box::new(wayland));
    }
    #[cfg(target_os = "macos")]
    if attributes.titlebar_overlay {
        use ::winit::platform::macos::WindowAttributesMacOS;
        winit = winit.with_platform_attributes(Box::new(
            WindowAttributesMacOS::default()
                .with_titlebar_transparent(true)
                .with_title_hidden(true)
                .with_fullsize_content_view(true),
        ));
    }
    #[cfg(target_os = "windows")]
    {
        use ::winit::platform::windows::WindowAttributesWindows;
        winit = winit.with_platform_attributes(Box::new(
            WindowAttributesWindows::default()
                .with_taskbar_icon(attributes.taskbar_icon.and_then(icon))
                .with_skip_taskbar(attributes.skip_taskbar)
                .with_no_redirection_bitmap(attributes.no_redirection_bitmap),
        ));
    }
    winit
}

fn icon(icon: WindowIcon) -> Option<Icon> {
    match icon {
        WindowIcon::Rgba {
            rgba,
            width,
            height,
        } => RgbaIcon::new(rgba, width, height).ok().map(Icon::from),
        #[cfg(target_os = "windows")]
        WindowIcon::Resource { name, size } => {
            ::winit::platform::windows::WinIcon::from_resource_name(
                &name,
                Some(dpi::PhysicalSize::new(size, size)),
            )
            .ok()
            .map(Icon::from)
        }
    }
}
