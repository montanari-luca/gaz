use std::io;
use std::path::Path;

use ardia_fs::arrival::{self, Placed};

#[cfg(test)]
thread_local! {
    static LEFT: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    pub(super) static ANOTHER_DISK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
struct Quit;

pub(super) fn point() {
    #[cfg(test)]
    if let Some(left) = LEFT.get() {
        LEFT.set(left.checked_sub(1));
        if left == 0 {
            std::panic::resume_unwind(Box::new(Quit));
        }
    }
}

pub(super) fn place_new(from: &Path, to: &Path) -> io::Result<Placed> {
    #[cfg(test)]
    if ANOTHER_DISK.get() {
        return Err(io::ErrorKind::CrossesDevices.into());
    }
    arrival::place_new(from, to)
}

#[cfg(test)]
pub(super) fn quits_after<R>(steps: usize, work: impl FnOnce() -> R) -> Option<R> {
    LEFT.set(Some(steps));
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
    LEFT.set(None);
    match done {
        Ok(done) => Some(done),
        Err(reason) if reason.is::<Quit>() => None,
        Err(reason) => std::panic::resume_unwind(reason),
    }
}
