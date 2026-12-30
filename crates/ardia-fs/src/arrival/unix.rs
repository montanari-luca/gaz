use std::io;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    crate::atomic::rename_excl_raw(libc::AT_FDCWD, from, libc::AT_FDCWD, to)
}

pub fn mark_from_internet(file: &Path) -> io::Result<()> {
    let mut permissions = std::fs::metadata(file)?.permissions();
    permissions.set_mode(permissions.mode() & 0o666);
    std::fs::set_permissions(file, permissions)
}
