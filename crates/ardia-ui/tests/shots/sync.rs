use super::*;
use ardia_state::schedule::{Scheduled, ScheduledPage, WallTime};
use ardia_ui::host_data::{SyncStatus, SyncedProfile};
use ardia_ui::open_later::{ask, draft, now};
use ardia_ui::sync_api::{
    DeviceKind, FolderInfo, JoinRequest, Joining, RemoteProfile, SendTarget, SyncAnswer,
    SyncEngineView, SyncState, relay_location,
};
use ardia_ui::sync_join::POLL;

const REFUSED: &str = "Cloudflare didn’t accept this token. Create a new one and try again.";

pub(super) fn folder(path: &str) -> FolderInfo {
    FolderInfo {
        path: path.to_owned(),
        default_path: "/Users/me/Library/Mobile Documents/com~apple~CloudDocs/Gaz Sync".into(),
        icloud_available: true,
        exists: true,
        writable: true,
        ..FolderInfo::default()
    }
}

pub(super) fn status(info: FolderInfo) -> SyncStatus {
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

pub(super) fn choose(shot: &mut Shot, selector: &str) {
    let at = bounds_of(shot, selector).center();
    click(shot, at, 1);
    shot.settle();
}

pub(super) fn type_text(shot: &mut Shot, text: &str) {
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
        save(&mut off, "login");
        choose(&mut off, "sync-relay-by-token");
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

fn first_setup(appearance: &str) -> Shot {
    let mut cx = headless();
    let host = MockUiHost::fresh();
    host.open_window(WindowKind::Main, Some("https://example.com/docs/start"))
        .expect("a window");
    host.dispatch(Action::UpdateSettings {
        patch: SettingsPatch::new().set("appearance", appearance),
        from_sync: false,
    });
    host.set_sync_status(SyncStatus {
        loaded: true,
        ..SyncStatus::default()
    });
    let shared: Arc<dyn UiHost> = host.clone();
    let handle = cx
        .update(|cx| ardia_ui::open_onboarding_window(shared, cx))
        .expect("the setup opens");
    let mut shot = Shot::of(cx, host, WindowId::new("onboarding"), handle);
    shot.settle();
    choose(&mut shot, "onboarding-intro-skip");
    for _ in 0..4 {
        shot.settle();
    }
    choose(&mut shot, "onboarding-skip");
    for _ in 0..4 {
        shot.settle();
    }
    shot
}

pub(super) fn shoot_sync_in_the_first_setup() {
    let relay = folder(&relay_location("gaz-relay.someone.workers.dev"));
    for appearance in ["light", "dark"] {
        let save = |shot: &mut Shot, name: &str| {
            shot.settle();
            shot.save(&format!("sync-first-run-{name}-{appearance}"), 0, 2000)
        };
        let mut set_up = first_setup(appearance);
        save(&mut set_up, "offer");
        choose(&mut set_up, "onboarding-sync-set-up");
        save(&mut set_up, "picked");
        choose(&mut set_up, "onboarding-next");
        save(&mut set_up, "login");
        choose(&mut set_up, "onboarding-sync-by-token");
        save(&mut set_up, "token");
        type_text(&mut set_up, "cftoken");
        set_up
            .host
            .queue_sync_answer(SyncAnswer::Failed(REFUSED.to_owned()));
        choose(&mut set_up, "onboarding-next");
        save(&mut set_up, "failed");
        choose(&mut set_up, "onboarding-next");
        save(&mut set_up, "kit");

        let mut join = first_setup(appearance);
        choose(&mut join, "onboarding-sync-connect");
        choose(&mut join, "onboarding-next");
        type_text(&mut join, "someone");
        save(&mut join, "name");
        choose(&mut join, "onboarding-next");
        save(&mut join, "waiting");
        poll(
            &mut join,
            SyncAnswer::Joining(Joining::Code("482913".into())),
        );
        save(&mut join, "code");
        let status = joined(&join.host, &relay);
        join.host.set_sync_status(status);
        poll(&mut join, SyncAnswer::Joining(Joining::Joined));
        save(&mut join, "joined");
    }
}

fn scheduling(host: &MockUiHost) -> SyncStatus {
    let profile = host.store().snapshot().last_active_profile();
    let mut status = status(folder(&relay_location("gaz-relay.someone.workers.dev")));
    status.device_id = Some("ME".into());
    let target = |id: &str, name: &str, kind: DeviceKind, opens_schedules: bool| SendTarget {
        id: id.into(),
        name: name.into(),
        kind,
        opens_schedules,
        takes_drops: false,
        os: None,
    };
    let targets = vec![
        target("PC", "Work PC", DeviceKind::Mac, true),
        target("PHONE", "Bea’s iPhone", DeviceKind::Phone, false),
    ];
    let page = |key: &str, url: &str, title: &str, days: i64, to: Option<&str>| ScheduledPage {
        key: format!("sched:{key}"),
        page: Scheduled {
            url: url.into(),
            title: title.into(),
            opens: WallTime::on(now().day() + days, 360),
            to: to.map(|id| vec![id.to_owned()]),
            from: "ME".into(),
            made_at: 0,
        },
    };
    let pages = vec![
        page("a", "https://website.com/", "", 1, None),
        page(
            "b",
            "https://news.example/",
            "The Morning Paper",
            3,
            Some("PC"),
        ),
    ];
    status.engine.send_targets = [(profile.clone(), targets)].into();
    status.engine.scheduled = [(profile, pages)].into();
    status
}

pub(super) fn shoot_scheduled_pages() {
    for appearance in ["light", "dark"] {
        let patch = || SettingsPatch::new().set("appearance", appearance);
        let save = |shot: &mut Shot, name: &str| {
            shot.save(&format!("sync-scheduled-{name}-{appearance}"), 0, 2000)
        };
        let mut list = Shot::settings(Pane::General, patch(), |host| {
            host.set_sync_status(scheduling(host));
        });
        reveal(&mut list, "sync-scheduledEdit:sched:b");
        save(&mut list, "list");
        choose(&mut list, "sync-scheduledEdit:sched:b");
        save(&mut list, "edit");

        let open = || {
            Shot::open(|host, _| {
                host.dispatch(Action::UpdateSettings {
                    patch: patch(),
                    from_sync: false,
                });
                host.set_sync_status(scheduling(host));
            })
        };
        let mut sheet = open();
        let host: Arc<dyn UiHost> = sheet.host.clone();
        let profile = host.store().snapshot().last_active_profile();
        let page = draft(
            "https://example.com/".into(),
            "Example Domain".into(),
            now(),
        );
        let answer = sheet
            .cx
            .update_window(sheet.handle, |_, window, cx| {
                ask(host, &profile, page, false, window, cx)
            })
            .expect("the window is open");
        sheet.settle();
        save(&mut sheet, "sheet");
        type_text(&mut sheet, "soon");
        choose(&mut sheet, "open-later-save");
        save(&mut sheet, "problem");
        drop(answer);

        let mut bar = open();
        key(&mut bar, "cmd-l");
        type_text(&mut bar, "open website.com on all devices tomorrow at 6am");
        save(&mut bar, "bar");
        bar.host.queue_sync_answer(SyncAnswer::Flag(true));
        key(&mut bar, "enter");
        save(&mut bar, "toast");
    }
}
