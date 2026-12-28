use std::time::Duration;

use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

pub fn since_last_input() -> Option<Duration> {
    let mut last = LASTINPUTINFO {
        cbSize: u32::try_from(size_of::<LASTINPUTINFO>()).ok()?,
        dwTime: 0,
    };
    let is_known = unsafe { GetLastInputInfo(&raw mut last) } != 0;
    let now = unsafe { GetTickCount() };
    is_known.then(|| Duration::from_millis(u64::from(now.wrapping_sub(last.dwTime))))
}
