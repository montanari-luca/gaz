use std::io;
use std::path::Path;

pub fn rename_new(_from: &Path, _to: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

pub fn mark_from_internet(_file: &Path) -> io::Result<()> {
    Ok(())
}
