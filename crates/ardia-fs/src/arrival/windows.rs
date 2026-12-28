use std::io;
use std::path::{Path, PathBuf};

use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_WRITE_THROUGH, MoveFileExW};

pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    let (from, to) = (
        crate::durable::wide_path(from)?,
        crate::durable::wide_path(to)?,
    );
    let moved = unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH) };
    if moved == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn zone_of(file: &Path) -> PathBuf {
    let mut stream = file.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    PathBuf::from(stream)
}

pub fn mark_from_internet(file: &Path) -> io::Result<()> {
    std::fs::write(zone_of(file), "[ZoneTransfer]\r\nZoneId=3\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marked_file_keeps_its_zone_when_it_moves() {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("one.cmd"), folder.path().join("two.cmd"));
        std::fs::write(&from, "echo").unwrap();
        mark_from_internet(&from).unwrap();
        rename_new(&from, &to).unwrap();
        let zone = std::fs::read_to_string(zone_of(&to)).unwrap();
        assert!(zone.contains("ZoneId=3"), "{zone}");
    }
}
