use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::Millis;

pub use ardia_sync_protocol::drops::{
    DROP, DropFile, DropRecord, Dropped, KEPT_MS, MAX_FILE_BYTES, MAX_TEXT_BYTES, MOST_DEVICES,
    PART_BYTES, TAKES_DROPS, as_a_file, name_on_disk, part_size, parts_of,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DropProblem {
    NeedsRelay,
    TooLarge,
    NotAFile,
    Unreadable,
    NoDevice,
    Unreachable,
    DayLimit,
    Full,
    Refused,
    GivenUp,
    SetUpAnew,
    Lost,
    Damaged,
    Expired,
    NoSpace,
    NoFolder,
    NotNow,
}

impl DropProblem {
    pub const ALL: [DropProblem; 17] = [
        DropProblem::NeedsRelay,
        DropProblem::TooLarge,
        DropProblem::NotAFile,
        DropProblem::Unreadable,
        DropProblem::NoDevice,
        DropProblem::Unreachable,
        DropProblem::DayLimit,
        DropProblem::Full,
        DropProblem::Refused,
        DropProblem::GivenUp,
        DropProblem::SetUpAnew,
        DropProblem::Lost,
        DropProblem::Damaged,
        DropProblem::Expired,
        DropProblem::NoSpace,
        DropProblem::NoFolder,
        DropProblem::NotNow,
    ];

    pub fn text(self) -> &'static str {
        match self {
            DropProblem::NeedsRelay => {
                "Files need a relay of your own. Set one up in Settings › General › Sync."
            }
            DropProblem::TooLarge => "This file is over 100 MB, the most that can be sent.",
            DropProblem::NotAFile => "A folder can’t be sent. Compress it first.",
            DropProblem::Unreadable => "This file couldn’t be read.",
            DropProblem::NoDevice => "No device can receive this yet. Update Gaz there first.",
            DropProblem::Unreachable => "Your relay can’t be reached. This goes on once it can.",
            DropProblem::DayLimit => {
                "Your relay reached Cloudflare’s free daily limit. This goes on after midnight UTC."
            }
            DropProblem::Full => {
                "Your relay is full. It gets room again as your devices receive what was sent."
            }
            DropProblem::Refused => "Your relay didn’t accept this file.",
            DropProblem::GivenUp => "Your relay couldn’t be reached for two days. Send it again.",
            DropProblem::SetUpAnew => "Sync was set up again before this was sent. Send it again.",
            DropProblem::Lost => "This file isn’t on your relay anymore. Send it again.",
            DropProblem::Damaged => "This file arrived damaged. Send it again.",
            DropProblem::Expired => {
                "This file waited 7 days and was deleted from your relay. Send it again."
            }
            DropProblem::NoSpace => "There isn’t enough free space on this disk.",
            DropProblem::NoFolder => "This file couldn’t be saved in your download folder.",
            DropProblem::NotNow => "Sync isn’t ready yet. Try again in a moment.",
        }
    }
}

pub fn file_to_send(file: &Path) -> Result<u64, DropProblem> {
    let meta = std::fs::metadata(file).map_err(|_| DropProblem::Unreadable)?;
    if !meta.is_file() {
        return Err(DropProblem::NotAFile);
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(DropProblem::TooLarge);
    }
    Ok(meta.len())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Contents {
    Text(Arc<str>),
    File {
        name: String,
        size: u64,
        path: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Moving {
        done: u64,
        parts: u64,
        waits: Option<DropProblem>,
    },
    Here,
    Failed(DropProblem),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parcel {
    pub id: String,
    pub to: Vec<String>,
    pub from: Option<String>,
    pub at: Millis,
    pub what: Contents,
    pub stage: Stage,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parcels {
    pub takes_files: bool,
    pub items: Vec<Parcel>,
}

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
}
