use super::*;
use ardia_ui::host_data::{SyncStatus, SyncedProfile};
use ardia_ui::sync_api::{
    FolderInfo, JoinRequest, Joining, RemoteProfile, SyncAnswer, SyncEngineView, SyncState,
    relay_location,
};
use ardia_ui::sync_join::POLL;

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

fn type_text(shot: &mut Shot, text: &str) {
    for letter in text.chars() {
        let key = gpui::Keystroke {
            key: letter.to_string(),
            key_char: Some(letter.to_string()),
            ..gpui::Keystroke::default()
        };
        shot.cx
            .update_window(shot.handle, |_, window, cx| {
                window.dispatch_keystroke(key, cx);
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
        type_text(&mut off, "cftoken");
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

fn invite() -> SyncAnswer {
    let code = image::GrayImage::from_fn(210, 210, |x, y| {
        let (column, row) = (x / 10, y / 10);
        image::Luma([if (column * 7 + row * 5 + column * row) % 3 == 0 {
            0
        } else {
            255
        }])
    });
    let mut bytes = std::io::Cursor::new(Vec::new());
    code.write_to(&mut bytes, image::ImageFormat::Png)
        .expect("a png");
    let image = gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes.into_inner());
    SyncAnswer::Image(Some(Arc::new(image)))
}

fn poll(shot: &mut Shot, answer: SyncAnswer) {
    shot.host.queue_sync_answer(answer);
    shot.cx.advance_clock(POLL);
    shot.settle();
}

fn joined(host: &MockUiHost, info: &FolderInfo) -> SyncStatus {
    let mut status = status(info.clone());
    status.engine.first_sync = true;
    for data_type in ["pinned", "bookmarks", "extensions", "settings"] {
        status.data_types.insert(data_type.into(), true);
    }
    status.profiles = vec![SyncedProfile {
        profile_id: host.store().snapshot().last_active_profile(),
        enabled: true,
    }];
    status.engine.remote_profiles = vec![RemoteProfile {
        sync_id: "work".into(),
        name: "Work".into(),
        color: "blue".into(),
        icon: None,
        shares_with: None,
        waiting: false,
        shared_by_others: false,
    }];
    status
}

pub(super) fn shoot_connecting_a_device() {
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
            shot.save(&format!("sync-pairing-{name}-{appearance}"), 0, 2000)
        };
        let mut on = open(&|host| host.set_sync_status(status(relay.clone())));
        choose(&mut on, "sync-connect");
        save(&mut on, "host-waiting");
        let request = |id: &str, name: &str, code: Option<&str>| JoinRequest {
            id: id.repeat(32),
            name: name.into(),
            code: code.map(str::to_owned),
            is_approved: false,
        };
        poll(
            &mut on,
            SyncAnswer::Requests(vec![
                request("a", "Work PC", Some("482913")),
                request("b", "Living Room Laptop", None),
            ]),
        );
        save(&mut on, "host-requests");
        on.host.queue_sync_answer(invite());
        choose(&mut on, "sync-show-code");
        let words = || SyncAnswer::Words(Some(["abandon"; 24].map(str::to_owned).to_vec()));
        on.host.queue_sync_answer(words());
        choose(&mut on, "sync-toggle-words");
        save(&mut on, "host-words");
        choose(&mut on, "sync-toggle-words");
        save(&mut on, "host-code");
        let crowd = ["a", "b", "c", "d", "e"].map(|id| request(id, "Work PC", Some("482913")));
        poll(&mut on, SyncAnswer::Requests(crowd.to_vec()));
        on.host.queue_sync_answer(words());
        choose(&mut on, "sync-toggle-words");
        save(&mut on, "host-crowd");

        let mut off = open(&|host| host.queue_sync_answer(SyncAnswer::Folder(Some(local.clone()))));
        choose(&mut off, "sync-join");
        save(&mut off, "join-name");
        type_text(&mut off, "someone");
        choose(&mut off, "sync-join-go");
        save(&mut off, "join-waiting");
        poll(
            &mut off,
            SyncAnswer::Joining(Joining::Code("482913".into())),
        );
        save(&mut off, "join-code");
        poll(
            &mut off,
            SyncAnswer::Joining(Joining::Over(
                "Nobody approved this device in time. Ask again.".into(),
            )),
        );
        save(&mut off, "join-over");
        choose(&mut off, "sync-join-go");
        let status = joined(&off.host, &relay);
        off.host.set_sync_status(status);
        poll(&mut off, SyncAnswer::Joining(Joining::Joined));
        save(&mut off, "joined");
    }
}
