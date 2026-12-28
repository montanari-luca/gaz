use std::fs::File;
use std::io::{self, ErrorKind};
use std::path::Path;

pub use crate::platform::arrival::mark_from_internet;
use crate::platform::arrival::rename_new;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placed {
    Here,
    NameTaken,
}

fn cannot_be_exclusive(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::Unsupported | ErrorKind::InvalidInput
    )
}

pub fn place_new(from: &Path, to: &Path) -> io::Result<Placed> {
    let placed = place_with(from, to, rename_new)?;
    if placed == Placed::Here
        && let Some(folder) = to.parent()
    {
        let _ = crate::durable::sync_folder(folder);
    }
    Ok(placed)
}

fn place_with(
    from: &Path,
    to: &Path,
    rename_new: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> io::Result<Placed> {
    match rename_new(from, to) {
        Ok(()) => Ok(Placed::Here),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(Placed::NameTaken),
        Err(error) if cannot_be_exclusive(&error) => claim_and_rename(from, to),
        Err(error) => Err(error),
    }
}

fn claim_and_rename(from: &Path, to: &Path) -> io::Result<Placed> {
    match File::create_new(to) {
        Ok(claim) => drop(claim),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => return Ok(Placed::NameTaken),
        Err(error) => return Err(error),
    }
    let is_empty =
        || std::fs::symlink_metadata(to).is_ok_and(|meta| meta.is_file() && meta.len() == 0);
    if !is_empty() {
        return Ok(Placed::NameTaken);
    }
    std::fs::rename(from, to)
        .map(|()| Placed::Here)
        .inspect_err(|_| {
            if is_empty() {
                let _ = std::fs::remove_file(to);
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unsupported(_: &Path, _: &Path) -> io::Result<()> {
        Err(ErrorKind::Unsupported.into())
    }

    #[test]
    fn a_file_never_takes_the_place_of_another() {
        for rename in [rename_new, unsupported] {
            let folder = tempfile::tempdir().unwrap();
            let at = |name: &str| folder.path().join(name);
            std::fs::write(at("one"), "one").unwrap();
            std::fs::write(at("two"), "two").unwrap();
            let place = |from: &str, to: &str| place_with(&at(from), &at(to), rename);
            assert_eq!(place("one", "two").unwrap(), Placed::NameTaken);
            assert_eq!(std::fs::read(at("two")).unwrap(), b"two");
            assert_eq!(std::fs::read(at("one")).unwrap(), b"one");
            assert_eq!(place("one", "three").unwrap(), Placed::Here);
            assert_eq!(std::fs::read(at("three")).unwrap(), b"one");
            assert!(!at("one").exists());
            assert!(place("one", "four").is_err());
            assert!(!at("four").exists(), "a failed move leaves nothing behind");
        }
    }

    #[test]
    fn a_missing_folder_is_an_error_and_not_a_taken_name() {
        let folder = tempfile::tempdir().unwrap();
        let from = folder.path().join("one");
        std::fs::write(&from, "one").unwrap();
        assert!(place_new(&from, &folder.path().join("gone").join("one")).is_err());
        assert!(from.exists());
    }
}
