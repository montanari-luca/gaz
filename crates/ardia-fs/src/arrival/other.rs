use std::io;
use std::path::Path;

#[cfg(unix)]
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    crate::atomic::rename_excl_raw(libc::AT_FDCWD, from, libc::AT_FDCWD, to)
}

#[cfg(not(unix))]
pub fn rename_new(_from: &Path, _to: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

pub fn mark_from_internet(file: &Path) -> io::Result<()> {
    let mut permissions = std::fs::metadata(file)?.permissions();
    if permissions.readonly() {
        return Ok(());
    }
    clear_run_bits(&mut permissions);
    std::fs::set_permissions(file, permissions)
}

#[cfg(unix)]
fn clear_run_bits(permissions: &mut std::fs::Permissions) {
    use std::os::unix::fs::PermissionsExt as _;
    permissions.set_mode(permissions.mode() & 0o666);
}

#[cfg(not(unix))]
fn clear_run_bits(_permissions: &mut std::fs::Permissions) {}
