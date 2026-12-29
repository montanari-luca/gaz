use ardia_sync_protocol::drops::carry::Sea;

use crate::relay::{Problem, Relay};

pub(super) struct RelaySea(pub(super) Relay);

impl Sea for RelaySea {
    fn place(&self) -> String {
        self.0.place()
    }

    fn put(&self, blob: &str, part: u64, sealed: Vec<u8>) -> Result<(), Problem> {
        self.0.put_part(blob, part, sealed)
    }

    fn get(&self, blob: &str, part: u64) -> Result<Option<Vec<u8>>, Problem> {
        self.0.part(blob, part)
    }

    fn delete(&self, blob: &str) -> Result<(), Problem> {
        self.0.delete_blob(blob)
    }
}
