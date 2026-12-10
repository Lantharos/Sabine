// ☢️ WARNING: RADIOACTIVE WINDOWS SLOP BELOW ☢️
//
// A window region clips everything DWM composes for the window, including
// its DirectComposition content and backdrop, and the window stops receiving
// input outside it. The system owns a region once SetWindowRgn accepts it.
// Windows 11 rounds a window's corners itself unless a region is set;
// Windows 10 ignores the corner preference and keeps square corners.

use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::{
        Dwm::{
            DWM_WINDOW_CORNER_PREFERENCE, DWMNCRENDERINGPOLICY, DWMNCRP_DISABLED,
            DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_NCRENDERING_POLICY,
            DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND, DwmSetWindowAttribute,
        },
        Gdi::{ExtCreateRegion, RDH_RECTANGLES, RGNDATA, RGNDATAHEADER, SetWindowRgn},
    },
};

use crate::WindowRegionRect;

/// Asks for the system's rounded corners on a window without a system frame.
pub(super) fn round_corners(hwnd: HWND) {
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&DWMWCP_ROUND as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
            size_of_val(&DWMWCP_ROUND) as u32,
        );
    }
}

/// Leaves out everything Windows draws around a window: its rounded corners,
/// its border and its shadow. Windows 10 has no border to remove and ignores
/// that part.
pub(super) fn drop_frame(hwnd: HWND) {
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&DWMWCP_DONOTROUND as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
            size_of_val(&DWMWCP_DONOTROUND) as u32,
        );
        let none = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&none as *const u32).cast(),
            size_of_val(&none) as u32,
        );
        let disabled = DWMNCRP_DISABLED;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_NCRENDERING_POLICY,
            (&disabled as *const DWMNCRENDERINGPOLICY).cast(),
            size_of_val(&disabled) as u32,
        );
    }
}

/// Limits the window to `rects`, in physical pixels, or lifts the limit.
pub(super) fn set_window_shape(hwnd: HWND, rects: Option<&[RECT]>) {
    let region = rects.map(create_region);
    unsafe {
        if SetWindowRgn(hwnd, region, true) == 0
            && let Some(region) = region
        {
            let _ = windows::Win32::Graphics::Gdi::DeleteObject(region.into());
        }
    }
}

pub(super) fn physical_rects(rects: &[WindowRegionRect], scale: f64) -> Vec<RECT> {
    let physical = |value: i32| (f64::from(value) * scale).round() as i32;
    rects
        .iter()
        .map(|rect| RECT {
            left: physical(rect.x),
            top: physical(rect.y),
            right: physical(rect.x + rect.width),
            bottom: physical(rect.y + rect.height),
        })
        .collect()
}

fn create_region(rects: &[RECT]) -> windows::Win32::Graphics::Gdi::HRGN {
    let header_words = size_of::<RGNDATAHEADER>() / size_of::<u32>();
    let rect_words = size_of::<RECT>() / size_of::<u32>();
    let mut data = vec![0_u32; header_words + rects.len() * rect_words];
    let bounds = rects.iter().fold(
        RECT {
            left: i32::MAX,
            top: i32::MAX,
            right: i32::MIN,
            bottom: i32::MIN,
        },
        |bounds, rect| RECT {
            left: bounds.left.min(rect.left),
            top: bounds.top.min(rect.top),
            right: bounds.right.max(rect.right),
            bottom: bounds.bottom.max(rect.bottom),
        },
    );
    let header = RGNDATAHEADER {
        dwSize: size_of::<RGNDATAHEADER>() as u32,
        iType: RDH_RECTANGLES,
        nCount: rects.len() as u32,
        nRgnSize: size_of_val(rects) as u32,
        rcBound: bounds,
    };
    unsafe {
        let start = data.as_mut_ptr();
        start.cast::<RGNDATAHEADER>().write(header);
        std::ptr::copy_nonoverlapping(
            rects.as_ptr(),
            start.add(header_words).cast::<RECT>(),
            rects.len(),
        );
        ExtCreateRegion(
            None,
            (data.len() * size_of::<u32>()) as u32,
            data.as_ptr().cast::<RGNDATA>(),
        )
    }
}
