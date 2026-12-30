use std::sync::Arc;

pub use ardia_sync_protocol::drops::{
    Contents, DROP, DropFile, DropProblem, DropRecord, Dropped, KEPT_MS, MAX_FILE_BYTES,
    MAX_TEXT_BYTES, MOST_DEVICES, PART_BYTES, Parcel, Parcels, Stage, TAKES_DROPS, as_a_file,
    file_to_send, name_on_disk, part_size, parts_of,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DropNotice {
    Text {
        key: String,
        from: Option<String>,
        text: Arc<str>,
    },
    File {
        from: Option<String>,
        name: String,
        path: String,
    },
    NotReceived {
        from: Option<String>,
        name: String,
        problem: DropProblem,
    },
    Sent {
        name: String,
        to: Vec<String>,
    },
    NotSent {
        name: String,
        problem: DropProblem,
    },
    TextNotSent {
        problem: DropProblem,
    },
}
