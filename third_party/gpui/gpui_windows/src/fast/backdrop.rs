//! `WindowBackgroundAppearance::Blurred` as Windows 11's own acrylic.
//!
//! Upstream blurs through the accent policy of `SetWindowCompositionAttribute`,
//! an undocumented Windows 10 API. It blurs what is behind the window but adds
//! none of acrylic's tint, luminosity or noise, so content drawn over it reads
//! only where whatever is behind the window happens to contrast with it: dark
//! text over a dark window behind disappears. Windows 11 22H2 (build 22621)
//! documents acrylic as a system backdrop, `DWMSBT_TRANSIENTWINDOW`, the
//! material its own menus and flyouts use, tinted for the light or dark theme.
//! Builds before it draw the window opaque instead.
//!
//! A system backdrop stays on the window until something replaces it, so the
//! appearances that draw none (`Opaque`, `Transparent`) put it back to
//! `DWMSBT_AUTO`, the default. That also removes a Mica backdrop the window
//! had before, which upstream leaves in place.

use std::sync::{Mutex, OnceLock, PoisonError};

use gpui::{BackdropAppearance, WindowBackgroundAppearance};
use windows::Win32::{
    Foundation::HWND,
    Graphics::Dwm::{
        DWM_SYSTEMBACKDROP_TYPE, DWMSBT_AUTO, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
        DwmSetWindowAttribute,
    },
};

/// The first Windows build with `DWMWA_SYSTEMBACKDROP_TYPE`.
const SYSTEM_BACKDROP_BUILD: u32 = 22621;

static SIDES: Mutex<Vec<(isize, bool)>> = Mutex::new(Vec::new());

/// Blurs what is behind the window with acrylic.
pub(crate) fn blur(hwnd: HWND) {
    // Drop an accent policy an earlier appearance set, so only the backdrop draws.
    crate::window::set_window_composition_attribute(hwnd, None, 0);
    set_system_backdrop(hwnd, DWMSBT_TRANSIENTWINDOW);
}

pub(crate) fn choose_side(hwnd: HWND, appearance: Option<BackdropAppearance>) -> bool {
    let dark = match appearance {
        Some(BackdropAppearance::Dark) => Some(true),
        Some(BackdropAppearance::Light) => Some(false),
        Some(BackdropAppearance::System) | None => None,
    };
    choose(
        &mut SIDES.lock().unwrap_or_else(PoisonError::into_inner),
        hwnd.0 as isize,
        dark,
    )
}

pub(crate) fn chosen_side(hwnd: HWND) -> Option<bool> {
    let sides = SIDES.lock().unwrap_or_else(PoisonError::into_inner);
    let window = hwnd.0 as isize;
    sides
        .iter()
        .find(|(known, _)| *known == window)
        .map(|(_, dark)| *dark)
}

fn choose(sides: &mut Vec<(isize, bool)>, window: isize, dark: Option<bool>) -> bool {
    let known = sides.iter().position(|(known, _)| *known == window);
    let before = known.map(|index| sides[index].1);
    match (known, dark) {
        (Some(index), Some(dark)) => sides[index].1 = dark,
        (Some(index), None) => drop(sides.swap_remove(index)),
        (None, Some(dark)) => sides.push((window, dark)),
        (None, None) => {}
    }
    before != dark
}

/// Removes a system backdrop an earlier appearance set.
pub(crate) fn clear(hwnd: HWND) {
    if has_system_backdrop() {
        set_system_backdrop(hwnd, DWMSBT_AUTO);
    }
}

pub(crate) fn drawn_appearance(
    requested: WindowBackgroundAppearance,
    composed: bool,
) -> WindowBackgroundAppearance {
    supported_appearance(requested, composed && has_system_backdrop())
}

fn supported_appearance(
    requested: WindowBackgroundAppearance,
    has_system_backdrop: bool,
) -> WindowBackgroundAppearance {
    match requested {
        WindowBackgroundAppearance::MicaBackdrop
        | WindowBackgroundAppearance::MicaAltBackdrop
        | WindowBackgroundAppearance::Blurred
            if !has_system_backdrop =>
        {
            WindowBackgroundAppearance::Opaque
        }
        _ => requested,
    }
}

fn set_system_backdrop(hwnd: HWND, backdrop: DWM_SYSTEMBACKDROP_TYPE) {
    // SAFETY: the attribute's value is a DWM_SYSTEMBACKDROP_TYPE, read for its size.
    let result = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop as *const _ as *const _,
            std::mem::size_of_val(&backdrop) as u32,
        )
    };
    if let Err(error) = result {
        log::warn!(
            "Setting the system backdrop to {} failed: {error}",
            backdrop.0
        );
    }
}

/// Whether this Windows has `DWMWA_SYSTEMBACKDROP_TYPE`, asked once per process.
fn has_system_backdrop() -> bool {
    static HAS: OnceLock<bool> = OnceLock::new();
    *HAS.get_or_init(|| {
        let mut version = unsafe { std::mem::zeroed() };
        let status = unsafe { windows::Wdk::System::SystemServices::RtlGetVersion(&mut version) };
        status.is_ok() && version.dwBuildNumber >= SYSTEM_BACKDROP_BUILD
    })
}

#[cfg(test)]
mod tests {
    use super::{choose, supported_appearance};
    use gpui::WindowBackgroundAppearance::{
        Blurred, LiquidGlass, MicaAltBackdrop, MicaBackdrop, Opaque, Transparent,
    };

    #[test]
    fn a_window_keeps_the_side_its_backdrop_chose_until_it_follows_the_app_again() {
        let mut sides = Vec::new();
        assert!(choose(&mut sides, 1, Some(true)));
        assert!(!choose(&mut sides, 1, Some(true)));
        assert!(choose(&mut sides, 2, Some(false)));
        assert!(choose(&mut sides, 1, Some(false)));
        assert_eq!(sides, [(1, false), (2, false)]);
        assert!(choose(&mut sides, 1, None));
        assert!(!choose(&mut sides, 1, None));
        assert_eq!(sides, [(2, false)]);
    }

    #[test]
    fn a_backdrop_request_without_a_system_backdrop_leaves_the_window_opaque() {
        for requested in [MicaBackdrop, MicaAltBackdrop, Blurred] {
            assert_eq!(supported_appearance(requested, false), Opaque);
            assert_eq!(supported_appearance(requested, true), requested);
        }
        for requested in [Opaque, Transparent, LiquidGlass] {
            assert_eq!(supported_appearance(requested, false), requested);
        }
    }
}
