use ardia_mobile_sync::{
    FolderEntry, FolderError, LocalFile, LocalStore, MemoryFolder, MemoryStore, StoreError,
    SyncFolder,
};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, OnceLock};

pub struct Fuse {
    pub store: Arc<MemoryStore>,
    pub folder: Arc<MemoryFolder>,
    left: AtomicI64,
    unreachable: OnceLock<String>,
}

impl Fuse {
    pub fn new(store: &Arc<MemoryStore>, folder: &Arc<MemoryFolder>, writes: i64) -> Arc<Fuse> {
        Arc::new(Fuse {
            store: Arc::clone(store),
            folder: Arc::clone(folder),
            left: AtomicI64::new(writes),
            unreachable: OnceLock::new(),
        })
    }

    pub fn never_reaches(&self, path: &str) {
        self.unreachable.set(path.to_owned()).ok();
    }

    fn reaches(&self, path: &str) -> Result<(), FolderError> {
        let is_out_of_reach = |out: &String| path.starts_with(out.as_str());
        if self.unreachable.get().is_some_and(is_out_of_reach) {
            return Err(FolderError::Io("out of reach".into()));
        }
        Ok(())
    }

    pub fn is_blown(&self) -> bool {
        self.left.load(Ordering::SeqCst) < 0
    }

    pub fn mend(&self) {
        self.last(i64::MAX);
    }

    pub fn last(&self, writes: i64) {
        self.left.store(writes, Ordering::SeqCst);
    }

    fn burns(&self) -> bool {
        self.left.fetch_sub(1, Ordering::SeqCst) > 0
    }
}

impl LocalStore for Fuse {
    fn read(&self, file: LocalFile) -> Result<Option<Vec<u8>>, StoreError> {
        LocalStore::read(self.store.as_ref(), file)
    }

    fn write(&self, file: LocalFile, bytes: &[u8]) -> Result<(), StoreError> {
        if !self.burns() {
            return Err(StoreError::Io("stopped".into()));
        }
        LocalStore::write(self.store.as_ref(), file, bytes)
    }

    fn remove(&self, file: LocalFile) -> Result<(), StoreError> {
        if !self.burns() {
            return Err(StoreError::Io("stopped".into()));
        }
        LocalStore::remove(self.store.as_ref(), file)
    }

    fn set_aside(&self, file: LocalFile, reason: &str) -> Result<(), StoreError> {
        self.store.set_aside(file, reason)
    }
}

impl SyncFolder for Fuse {
    fn list(&self, path: &str) -> Result<Vec<FolderEntry>, FolderError> {
        self.reaches(path)?;
        self.folder.list(path)
    }

    fn read(&self, path: &str, max_bytes: u64) -> Result<Vec<u8>, FolderError> {
        self.reaches(path)?;
        self.folder.read(path, max_bytes)
    }

    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), FolderError> {
        if !self.burns() {
            return Err(FolderError::Io("stopped".into()));
        }
        self.reaches(path)?;
        SyncFolder::write(self.folder.as_ref(), path, bytes)
    }

    fn create_directory(&self, path: &str) -> Result<(), FolderError> {
        self.folder.create_directory(path)
    }

    fn remove(&self, path: &str) -> Result<(), FolderError> {
        SyncFolder::remove(self.folder.as_ref(), path)
    }
}
