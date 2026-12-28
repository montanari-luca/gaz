use super::*;
use ardia_ui::host_data::SyncStatus;
use ardia_ui::sync_api::{FolderInfo, SyncAnswer, SyncEngineView, SyncState, relay_location};

const REFUSED: &str = "Cloudflare didn’t accept this token. Create a new one and try again.";

fn folder(path: &str) -> FolderInfo {
    FolderInfo {
        path: path.to_owned(),
        default_path: "/Users/me/Library/Mobile Documents/com~apple~CloudDocs/Gaz Sync".into(),
        icloud_available: true,
        exists: true,
        writable: true,
        ..FolderInfo::default()
    }
}

fn status(info: FolderInfo) -> SyncStatus {
    SyncStatus {
        loaded: true,
        enabled: true,
        folder: Some(info.path.clone()),
        engine: SyncEngineView {
            state: SyncState::Updated,
            folder_info: Some(info),
            ..SyncEngineView::default()
        },
        ..SyncStatus::default()
    }
}

fn choose(shot: &mut Shot, selector: &str) {
    let at = bounds_of(shot, selector).center();
    click(shot, at, 1);
    shot.settle();
}

fn type_a_token(shot: &mut Shot) {
    for letter in ["c", "f", "t", "o", "k", "e", "n"] {
        shot.cx
            .update_window(shot.handle, |_, window, cx| {
                window.dispatch_keystroke(gpui::Keystroke::parse(letter).expect("a letter"), cx);
            })
            .expect("the window is open");
    }
    shot.settle();
}

pub(super) fn shoot_the_relay_setup() {
    let local = folder("/Users/me/Library/Mobile Documents/com~apple~CloudDocs/Gaz Sync");
    let relay = folder(&relay_location("gaz-relay.someone.workers.dev"));
    for appearance in ["light", "dark"] {
        let open = |prepare: &dyn Fn(&MockUiHost)| {
            let mut shot = Shot::settings(
                Pane::General,
                SettingsPatch::new().set("appearance", appearance),
                prepare,
            );
            reveal(&mut shot, "sync-section");
            shot
        };
        let save = |shot: &mut Shot, name: &str| {
            shot.save(&format!("sync-relay-{name}-{appearance}"), 0, 2000)
        };
        let mut off = open(&|host| host.queue_sync_answer(SyncAnswer::Folder(Some(local.clone()))));
        save(&mut off, "off");
        choose(&mut off, "sync-relay");
        save(&mut off, "start");
        type_a_token(&mut off);
        off.host
            .queue_sync_answer(SyncAnswer::Failed(REFUSED.to_owned()));
        choose(&mut off, "sync-relay-go");
        assert!(drawn(&mut off, "sync-relay-error").is_some());
        save(&mut off, "failed");
        off.host
            .queue_sync_answer(SyncAnswer::RelayFound(relay.path.clone()));
        choose(&mut off, "sync-relay-go");
        assert!(drawn(&mut off, "sync-relay-start-over").is_some());
        save(&mut off, "found");
        for (info, name) in [(&local, "on-folder"), (&relay, "on-relay")] {
            let mut on = open(&|host| host.set_sync_status(status(info.clone())));
            save(&mut on, name);
        }
    }
}
