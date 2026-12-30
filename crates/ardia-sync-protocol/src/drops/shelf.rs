use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ardia_fs::arrival::{self, Placed};
use ardia_fs::durable;
use ardia_fs::fs_modes::UnixMode;
use ardia_sync_core::SyncKeys;
use parking_lot::Mutex;
use sha2::{Digest as _, Sha256};
use zeroize::Zeroizing;

use super::ledger::{Texts, Unread};
use super::{DropFile, DropProblem, MAX_FILE_BYTES, PART_BYTES, name_on_disk, part_size, parts_of};
use crate::local_files::clean_name;

const ROOT: &str = "Drops";
const TEXTS: &str = "Texts";
const SENDING: &str = "Sending";
const RECEIVING: &str = "Receiving";
const SENT: &str = "sent";
const ON_THE_WAY: &str = ".ardia-download-";
const MOST_COPIES: usize = 9_999;
const PIECE_BYTES: usize = 1 << 20;

pub enum Staged {
    Here(Vec<u8>),
    Sent,
}

pub struct Shelf {
    root: PathBuf,
    making: Mutex<HashSet<String>>,
    shown: Mutex<HashMap<String, Arc<str>>>,
}

pub struct Making<'a> {
    shelf: &'a Shelf,
    id: String,
}

impl Drop for Making<'_> {
    fn drop(&mut self) {
        self.shelf.making.lock().remove(&self.id);
    }
}

#[must_use]
pub fn problem_of(error: &io::Error, otherwise: DropProblem) -> DropProblem {
    match error.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => DropProblem::NoSpace,
        _ => otherwise,
    }
}

fn private_folder(folder: &Path) -> io::Result<()> {
    DirBuilder::new()
        .recursive(true)
        .unix_mode(0o700)
        .create(folder)
}

fn seal_scope(keys: &SyncKeys, parts: u64) -> String {
    keys.scope_tag(&format!("drop/{parts}"))
}

#[must_use]
pub fn seal_part(
    keys: &SyncKeys,
    blob: &str,
    parts: u64,
    part: u64,
    bytes: &[u8],
) -> Option<Vec<u8>> {
    keys.seal(bytes, &seal_scope(keys, parts), &format!("{blob}/{part}"))
        .ok()
}

#[must_use]
pub fn open_part(
    keys: &SyncKeys,
    file: &DropFile,
    part: u64,
    sealed: &[u8],
) -> Option<Zeroizing<Vec<u8>>> {
    let scope = seal_scope(keys, file.parts());
    let id = format!("{}/{part}", file.blob);
    let bytes = keys.open(sealed, &scope, &id).ok()?;
    (bytes.len() as u64 == part_size(file.size, part)).then_some(bytes)
}

fn hex(digest: impl AsRef<[u8]>) -> String {
    let mut text = String::new();
    for byte in digest.as_ref() {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

fn hash_of(file: &mut File) -> io::Result<(u64, String)> {
    file.seek(SeekFrom::Start(0))?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    let mut size = 0;
    loop {
        match file.read(&mut buffer) {
            Ok(0) => return Ok((size, hex(hash.finalize()))),
            Ok(read) => {
                hash.update(buffer.get(..read).unwrap_or_default());
                size += read as u64;
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}

#[must_use]
pub fn is_the_file(path: &Path, file: &DropFile) -> bool {
    let is_that_long =
        std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() == file.size);
    is_that_long
        && File::open(path)
            .and_then(|mut open| hash_of(&mut open))
            .is_ok_and(|(size, hash)| size == file.size && hash == file.sha256)
}

fn bytes_of(size: u64) -> usize {
    usize::try_from(size).unwrap_or(usize::MAX)
}

fn fill(from: &mut impl Read, buffer: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while let Some(rest) = buffer.get_mut(filled..).filter(|rest| !rest.is_empty()) {
        match from.read(rest) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(filled)
}

fn gone(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

impl Shelf {
    #[must_use]
    pub fn new(data_dir: &Path) -> Self {
        Self {
            root: data_dir.join(ROOT),
            making: Mutex::default(),
            shown: Mutex::default(),
        }
    }

    #[must_use]
    pub fn make(&self, id: &str) -> Making<'_> {
        self.making.lock().insert(id.to_owned());
        Making {
            shelf: self,
            id: id.to_owned(),
        }
    }

    pub fn clear(&self) {
        self.shown.lock().clear();
        if let Err(error) = std::fs::remove_dir_all(&self.root)
            && error.kind() != ErrorKind::NotFound
        {
            log::warn!(
                "[sync] files that were being sent stay behind: {:?}",
                error.kind()
            );
        }
    }

    pub fn sweep(&self, in_use: impl FnOnce() -> Option<HashSet<String>>) {
        let making = self.making.lock();
        let Some(in_use) = in_use() else {
            return;
        };
        self.shown.lock().retain(|id, _| in_use.contains(id));
        for part in [TEXTS, SENDING, RECEIVING] {
            let Ok(entries) = std::fs::read_dir(self.root.join(part)) else {
                continue;
            };
            for entry in entries.flatten() {
                let name = entry.file_name();
                let id = name.to_string_lossy();
                let is_being_made = id.starts_with('.') && !making.is_empty();
                if is_being_made || in_use.contains(&*id) || making.contains(&*id) {
                    continue;
                }
                let removed = if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    std::fs::remove_dir_all(entry.path())
                } else {
                    std::fs::remove_file(entry.path())
                };
                if let Err(error) = removed {
                    log::debug!("[sync] a sent file’s leftovers stay: {:?}", error.kind());
                }
            }
        }
    }

    pub fn texts<'a>(&'a self, keys: &'a SyncKeys) -> SealedTexts<'a> {
        SealedTexts { shelf: self, keys }
    }

    fn staged(&self, blob: &str, part: u64) -> PathBuf {
        self.root
            .join(SENDING)
            .join(blob)
            .join(format!("{part:02}"))
    }

    pub fn stage(
        &self,
        source: &Path,
        blob: &str,
        keys: &SyncKeys,
    ) -> Result<DropFile, DropProblem> {
        let unreadable = |error: io::Error| problem_of(&error, DropProblem::Unreadable);
        let meta = std::fs::metadata(source).map_err(unreadable)?;
        if !meta.is_file() {
            return Err(DropProblem::NotAFile);
        }
        let name = source.file_name().ok_or(DropProblem::Unreadable)?;
        let mut open = File::open(source).map_err(unreadable)?;
        self.stage_from(&mut open, meta.len(), &name.to_string_lossy(), blob, keys)
    }

    pub fn stage_from(
        &self,
        from: &mut impl Read,
        size: u64,
        name: &str,
        blob: &str,
        keys: &SyncKeys,
    ) -> Result<DropFile, DropProblem> {
        if size > MAX_FILE_BYTES {
            return Err(DropProblem::TooLarge);
        }
        let unreadable = |error: io::Error| problem_of(&error, DropProblem::Unreadable);
        private_folder(&self.root.join(SENDING).join(blob)).map_err(unreadable)?;
        let parts = parts_of(size);
        let mut hash = Sha256::new();
        let mut buffer = Zeroizing::new(vec![0; bytes_of(PART_BYTES)]);
        for part in 0..parts {
            let expected = bytes_of(part_size(size, part));
            let bytes = buffer.get_mut(..expected).ok_or(DropProblem::Unreadable)?;
            if fill(from, bytes).map_err(unreadable)? != expected {
                return Err(DropProblem::Unreadable);
            }
            hash.update(&*bytes);
            let sealed =
                seal_part(keys, blob, parts, part, bytes).ok_or(DropProblem::Unreadable)?;
            let mut to = File::create_new(self.staged(blob, part)).map_err(unreadable)?;
            to.write_all(&sealed)
                .and_then(|()| to.sync_all())
                .map_err(unreadable)?;
            super::steps::point();
        }
        if fill(from, &mut [0]).map_err(unreadable)? > 0 {
            return Err(DropProblem::Unreadable);
        }
        Ok(DropFile {
            name: clean_name(name),
            size,
            sha256: hex(hash.finalize()),
            blob: blob.to_owned(),
        })
    }

    pub fn staged_part(&self, blob: &str, part: u64) -> io::Result<Staged> {
        let place = self.staged(blob, part);
        match std::fs::read(&place) {
            Ok(sealed) => Ok(Staged::Here(sealed)),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                std::fs::metadata(place.with_extension(SENT)).map(|_| Staged::Sent)
            }
            Err(error) => Err(error),
        }
    }

    pub fn was_sent(&self, blob: &str, part: u64) -> io::Result<()> {
        let place = self.staged(blob, part);
        let sent = place.with_extension(SENT);
        std::fs::rename(place, &sent)?;
        super::steps::point();
        OpenOptions::new()
            .write(true)
            .open(sent)
            .and_then(|sent| sent.set_len(0))
    }

    pub fn drop_staged(&self, blob: &str) {
        let _ = std::fs::remove_dir_all(self.root.join(SENDING).join(blob));
    }

    #[must_use]
    pub fn partial(&self, id: &str) -> PathBuf {
        self.root.join(RECEIVING).join(id)
    }

    pub fn parts_here(&self, id: &str, file: &DropFile) -> io::Result<u64> {
        let place = self.partial(id);
        let length = match std::fs::symlink_metadata(&place) {
            Ok(meta) => meta.len(),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(0),
            Err(error) => return Err(error),
        };
        if length == file.size && length > 0 {
            return Ok(file.parts());
        }
        let whole = (length / PART_BYTES).min(file.parts() - 1);
        OpenOptions::new()
            .write(true)
            .open(place)?
            .set_len(whole * PART_BYTES)?;
        Ok(whole)
    }

    pub fn add_part(&self, id: &str, part: u64, bytes: &[u8]) -> io::Result<()> {
        private_folder(&self.root.join(RECEIVING))?;
        let mut partial = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.partial(id))?;
        partial.seek(SeekFrom::Start(part * PART_BYTES))?;
        for piece in bytes.chunks(PIECE_BYTES) {
            partial.write_all(piece)?;
            super::steps::point();
        }
        Ok(())
    }

    pub fn is_whole(&self, id: &str, file: &DropFile) -> io::Result<bool> {
        let place = self.partial(id);
        OpenOptions::new().write(true).open(&place)?.sync_all()?;
        Ok(is_the_file(&place, file))
    }

    #[must_use]
    pub fn has_partial(&self, id: &str) -> bool {
        self.partial(id).symlink_metadata().is_ok()
    }

    pub fn drop_partial(&self, id: &str) -> io::Result<()> {
        gone(&self.partial(id))
    }

    pub fn place(
        &self,
        id: &str,
        file: &DropFile,
        folder: &Path,
        mut announce: impl FnMut(&Path) -> bool,
    ) -> io::Result<Option<PathBuf>> {
        if !folder.is_dir() {
            std::fs::create_dir(folder)?;
        }
        let partial = self.partial(id);
        let on_the_way = folder.join(format!("{ON_THE_WAY}{id}"));
        gone(&on_the_way)?;
        if let Err(error) = arrival::mark_from_internet(&partial) {
            log::warn!("[sync] a received file wasn't marked: {:?}", error.kind());
        }
        for copy in 0..=MOST_COPIES {
            let place = folder.join(name_on_disk(&file.name, copy));
            if place.symlink_metadata().is_ok() {
                continue;
            }
            if !announce(&place) {
                return Ok(None);
            }
            let placed = match super::steps::place_new(&partial, &place) {
                Err(error) if error.kind() == ErrorKind::CrossesDevices => {
                    Self::carry_over(&partial, &on_the_way, &place)
                }
                placed => placed,
            };
            match placed? {
                Placed::Here => {
                    super::steps::point();
                    return Ok(Some(place));
                }
                Placed::NameTaken => {}
            }
        }
        Err(ErrorKind::AlreadyExists.into())
    }

    fn carry_over(partial: &Path, on_the_way: &Path, place: &Path) -> io::Result<Placed> {
        let carried = std::fs::copy(partial, on_the_way)
            .and_then(|_| OpenOptions::new().write(true).open(on_the_way)?.sync_all())
            .and_then(|()| {
                super::steps::point();
                if let Err(error) = arrival::mark_from_internet(on_the_way) {
                    log::warn!("[sync] a received file wasn't marked: {:?}", error.kind());
                }
                arrival::place_new(on_the_way, place)
            });
        if !matches!(carried, Ok(Placed::Here)) {
            let _ = gone(on_the_way);
        }
        carried
    }
}

pub struct SealedTexts<'a> {
    shelf: &'a Shelf,
    keys: &'a SyncKeys,
}

impl SealedTexts<'_> {
    #[must_use]
    pub fn shown(&self, id: &str) -> Option<Arc<str>> {
        if let Some(text) = self.shelf.shown.lock().get(id) {
            return Some(Arc::clone(text));
        }
        let text: Arc<str> = self.text(id).ok()?.into();
        let mut shown = self.shelf.shown.lock();
        shown.insert(id.to_owned(), Arc::clone(&text));
        Some(text)
    }
}

impl Texts for SealedTexts<'_> {
    fn text(&self, id: &str) -> Result<String, Unread> {
        let place = self.shelf.root.join(TEXTS).join(id);
        let sealed = std::fs::read(place).map_err(|error| match error.kind() {
            ErrorKind::NotFound => Unread::Lost,
            _ => Unread::NotNow,
        })?;
        let text = self.keys.open_local(&sealed, &format!("drop/{id}"));
        let text = text.map_err(|_| Unread::Lost)?;
        String::from_utf8(text.to_vec()).map_err(|_| Unread::Lost)
    }

    fn keep(&self, id: &str, text: &str) -> bool {
        let folder = self.shelf.root.join(TEXTS);
        let Ok(sealed) = self.keys.seal_local(text.as_bytes(), &format!("drop/{id}")) else {
            return false;
        };
        private_folder(&folder)
            .and_then(|()| {
                let options = durable::Options::PLAIN.private();
                durable::replace(&folder.join(id), &sealed, options)
            })
            .inspect_err(|error| {
                log::warn!("[sync] a sent text couldn't be kept: {:?}", error.kind());
            })
            .is_ok()
    }
}
