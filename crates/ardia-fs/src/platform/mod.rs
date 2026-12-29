#[cfg_attr(unix, path = "../arrival/unix.rs")]
#[cfg_attr(windows, path = "../arrival/windows.rs")]
#[cfg_attr(not(any(unix, windows)), path = "../arrival/unsupported.rs")]
pub(crate) mod arrival;
#[cfg(target_vendor = "apple")]
#[path = "../atomic/macos.rs"]
pub(crate) mod atomic;
#[cfg(all(unix, not(target_vendor = "apple")))]
#[path = "../atomic/platform/mod.rs"]
pub(crate) mod atomic;
#[cfg(unix)]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_vendor = "apple", path = "ios.rs")]
mod backend;
#[cfg(all(unix, not(target_vendor = "apple")))]
pub(crate) use backend::rename;
#[cfg(unix)]
pub(crate) use backend::{beneath, posix};
#[path = "../file_coordination/platform.rs"]
pub(crate) mod file_coordination;
