use ardia_theme::WindowTreatment;
use std::cell::Cell;

use super::glass_permitted;

thread_local! {
    static BLURS_BEHIND_WINDOWS: Cell<bool> = const { Cell::new(false) };
}

pub fn note_blurs_behind_windows(blurs: bool) {
    BLURS_BEHIND_WINDOWS.set(blurs);
}

pub(super) fn blurs_behind_windows() -> bool {
    BLURS_BEHIND_WINDOWS.get()
}

pub fn see_through_allowed() -> bool {
    blurs_behind_windows() && glass_permitted()
}

pub fn window_ground(treatment: &WindowTreatment) -> WindowTreatment {
    if !blurs_behind_windows() {
        treatment.clone()
    } else if glass_permitted() {
        treatment.see_through()
    } else {
        treatment.solid()
    }
}
