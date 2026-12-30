#[cfg(target_os = "android")]
use libc::__errno as errno;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use libc::__errno_location as errno;
#[cfg(target_os = "ios")]
use libc::__error as errno;

pub fn clear_errno() {
    unsafe {
        *errno() = 0;
    }
}

pub fn random_u32() -> u32 {
    uuid::Uuid::new_v4().as_u64_pair().0 as u32
}
