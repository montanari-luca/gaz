#[cfg_attr(unix, path = "../arrival/unix.rs")]
#[cfg_attr(windows, path = "../arrival/windows.rs")]
#[cfg_attr(not(any(unix, windows)), path = "../arrival/unsupported.rs")]
pub(crate) mod arrival;
#[cfg(unix)]
#[path = "../atomic/platform/mod.rs"]
pub(crate) mod atomic;
#[cfg(unix)]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "android", path = "android.rs")]
mod backend;
#[cfg(unix)]
pub(crate) use backend::{beneath, posix, rename};
#[path = "../file_coordination/platform.rs"]
pub(crate) mod file_coordination;
