use ardia_state::downloads::{Download, DownloadState};

use super::{FILE_MANAGER, awaits_keep};
use crate::host::NativeMenuItem;
use crate::platform_copy::TRASH_NOUN;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadMenuItem {
    WhenDone,
    Keep,
    Discard,
    Pause,
    Resume,
    Cancel,
    Open,
    Reveal,
    Send,
    CopyLink,
    Remove,
    Trash,
}

pub fn download_menu_choice(id: &str) -> Option<DownloadMenuItem> {
    Some(match id {
        "whenDone" => DownloadMenuItem::WhenDone,
        "keep" => DownloadMenuItem::Keep,
        "discard" => DownloadMenuItem::Discard,
        "pause" => DownloadMenuItem::Pause,
        "resume" => DownloadMenuItem::Resume,
        "cancel" => DownloadMenuItem::Cancel,
        "open" => DownloadMenuItem::Open,
        "reveal" => DownloadMenuItem::Reveal,
        "send" => DownloadMenuItem::Send,
        "copy" => DownloadMenuItem::CopyLink,
        "remove" => DownloadMenuItem::Remove,
        "trash" => DownloadMenuItem::Trash,
        _ => return None,
    })
}

pub fn download_menu(
    download: &Download,
    exists: bool,
    opens_when_done: bool,
    sends: bool,
) -> Vec<NativeMenuItem> {
    let downloading = download.state == DownloadState::Downloading;
    let file_exists = download.state == DownloadState::Finished && exists;
    let mut items = if awaits_keep(download) {
        vec![
            NativeMenuItem::new("keep", "Keep", "checkmark.circle"),
            NativeMenuItem::new("discard", "Discard", "xmark.circle"),
        ]
    } else if downloading {
        vec![
            NativeMenuItem::new("whenDone", "Open When Done", "").checked(opens_when_done),
            if download.paused {
                NativeMenuItem::new("resume", "Resume", "play")
            } else {
                NativeMenuItem::new("pause", "Pause", "pause")
            },
            NativeMenuItem::new("cancel", "Cancel", "xmark.circle"),
        ]
    } else {
        vec![
            NativeMenuItem::new("open", "Open", "arrow.up.forward.app").enabled(file_exists),
            NativeMenuItem::new("reveal", format!("Show in {FILE_MANAGER}"), "folder")
                .enabled(file_exists),
        ]
    };
    if sends && file_exists {
        items.push(NativeMenuItem::new(
            "send",
            crate::send_to_device::TITLE,
            crate::send_to_device::ICON,
        ));
    }
    items.push(NativeMenuItem::separator());
    items.push(
        NativeMenuItem::new("copy", "Copy Link", "link").enabled(!download.address_cleared()),
    );
    items.push(NativeMenuItem::separator());
    items.push(
        NativeMenuItem::new("remove", "Remove from List", "minus.circle").enabled(!downloading),
    );
    if file_exists {
        items.push(NativeMenuItem::new(
            "trash",
            format!("Move to {TRASH_NOUN}"),
            "trash",
        ));
    }
    items
}
