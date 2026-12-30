use std::path::PathBuf;

use super::sync::{choose, folder, status, type_text};
use super::*;
use ardia_state::drops::{Contents, DropProblem, Parcel, Parcels, Stage};
use ardia_state::windows::{TOAST_ACTION_MS, Toast, ToastKind, next_toast_id};
use ardia_ui::host_data::SyncStatus;
use ardia_ui::send_to_device::{Load, ask};
use ardia_ui::sync_api::{
    DeviceKind, RemoteTab, RemoteTabs, SendTarget, SyncAnswer, relay_location,
};

const MINUTE: i64 = 60_000;

fn parcel(id: &str, to: Option<&str>, what: Contents, stage: Stage, age: i64) -> Parcel {
    Parcel {
        id: id.into(),
        to: to.map(str::to_owned).into_iter().collect(),
        from: to.is_none().then(|| "Studio".to_owned()),
        at: ardia_state::store::now_ms() - age,
        what,
        stage,
    }
}

fn file(name: &str) -> Contents {
    Contents::File {
        name: name.into(),
        size: 24_000_000,
        path: Some(format!("/Users/me/Downloads/{name}")),
    }
}

fn items() -> Vec<Parcel> {
    let moving = |done, waits| Stage::Moving {
        done,
        parts: 13,
        waits,
    };
    let words = "Dinner on Saturday: 8 PM, Via Roma 12.\nBring the blue folder and the keys.";
    vec![
        parcel(
            "a",
            Some("Work PC"),
            file("Holiday.mov"),
            moving(5, None),
            0,
        ),
        parcel(
            "b",
            Some("Work PC"),
            file("Archive.zip"),
            moving(0, Some(DropProblem::DayLimit)),
            0,
        ),
        parcel(
            "c",
            None,
            Contents::Text(words.into()),
            Stage::Here,
            5 * MINUTE,
        ),
        parcel("d", None, file("Contract.pdf"), Stage::Here, 90 * MINUTE),
        parcel(
            "e",
            None,
            file("Old plan.pdf"),
            Stage::Failed(DropProblem::Expired),
            200 * MINUTE,
        ),
    ]
}

fn sending(host: &MockUiHost, location: &str, items: Vec<Parcel>) -> SyncStatus {
    let profile = host.store().snapshot().last_active_profile();
    let mut status = status(folder(location));
    status.device_id = Some("ME".into());
    let target = |id: &str, name: &str, kind: DeviceKind, takes_drops: bool| SendTarget {
        id: id.into(),
        name: name.into(),
        kind,
        opens_schedules: takes_drops,
        takes_drops,
        os: None,
    };
    let targets = vec![
        target("PC", "Work PC", DeviceKind::Mac, true),
        target("STUDIO", "Studio", DeviceKind::Mac, true),
        target("PHONE", "Bea’s iPhone", DeviceKind::Phone, false),
    ];
    let takes_files = ardia_ui::sync_api::relay_address(location).is_some();
    let parcels = Parcels { takes_files, items };
    status.engine.send_targets = [(profile.clone(), targets)].into();
    status.engine.parcels = [(profile, parcels)].into();
    status
}

fn window(appearance: &'static str, location: &str, items: Vec<Parcel>) -> Shot {
    Shot::open(|host, _| {
        host.dispatch(Action::UpdateSettings {
            patch: SettingsPatch::new().set("appearance", appearance),
            from_sync: false,
        });
        host.set_sync_status(sending(host, location, items));
    })
}

fn sheet(shot: &mut Shot, load: Load) {
    let host: Arc<dyn UiHost> = shot.host.clone();
    let profile = host.store().snapshot().last_active_profile();
    let answer = shot
        .cx
        .update_window(shot.handle, |_, window, cx| {
            ask(host, profile, load, window, cx)
        })
        .expect("the window is open");
    drop(answer);
    shot.settle();
}

fn notice(shot: &mut Shot, kind: ToastKind, message: &str, action: Option<&str>) {
    let now = ardia_state::store::now_ms();
    let window = shot.host.store().snapshot().window_order[0].clone();
    shot.host.dispatch(Action::PushToast {
        window,
        toast: Toast {
            id: next_toast_id(),
            kind,
            message: message.into(),
            action: action.map(str::to_owned),
            icon: (kind == ToastKind::Info).then(|| "paperplane".into()),
            created_at: now,
            expires_at: Some(now + TOAST_ACTION_MS),
        },
    });
    shot.settle();
}

pub(super) fn shoot_sending_to_a_device() {
    let relay = relay_location("gaz-relay.someone.workers.dev");
    let plan: PathBuf = std::env::temp_dir().join(format!("gaz-shot-{}", std::process::id()));
    std::fs::create_dir_all(&plan).expect("a folder");
    let plan = plan.join("Plan.pdf");
    std::fs::write(&plan, vec![0_u8; 2_400_000]).expect("a file");
    for appearance in ["light", "dark"] {
        let save = |shot: &mut Shot, name: &str| {
            shot.settle();
            shot.save(&format!("sync-send-{name}-{appearance}"), 0, 2000)
        };
        let mut empty = window(appearance, &relay, Vec::new());
        sheet(&mut empty, Load::Nothing);
        save(&mut empty, "empty");
        choose(&mut empty, "send-go");
        save(&mut empty, "problem");

        let mut text = window(appearance, &relay, items());
        sheet(&mut text, Load::Nothing);
        type_text(&mut text, "See https://example.com");
        save(&mut text, "text");

        let mut file = window(appearance, &relay, Vec::new());
        sheet(&mut file, Load::File(plan.clone()));
        std::thread::sleep(std::time::Duration::from_millis(100));
        save(&mut file, "file");
        let refused = SyncAnswer::Sent(Err(DropProblem::NoDevice));
        file.host.queue_sync_answer(refused);
        choose(&mut file, "send-go");
        save(&mut file, "refused");

        let mut plain = window(appearance, "/Users/me/Dropbox/Gaz Sync", Vec::new());
        sheet(&mut plain, Load::Nothing);
        save(&mut plain, "folder");

        let mut off = window(appearance, &relay, Vec::new());
        off.host.set_sync_status(SyncStatus::default());
        sheet(&mut off, Load::Nothing);
        save(&mut off, "off");

        let mut told = window(appearance, &relay, items());
        notice(
            &mut told,
            ToastKind::Info,
            "Text from Studio\nDinner on Saturday: 8 PM, Via Roma 12. Bring the blue folder and the keys.",
            Some("copySentText:c"),
        );
        save(&mut told, "notice-text");
        let mut came = window(appearance, &relay, Vec::new());
        notice(
            &mut came,
            ToastKind::Info,
            "File from Studio\nContract.pdf",
            Some("reveal:/Users/me/Downloads/Contract.pdf"),
        );
        save(&mut came, "notice-file");
        let mut lost = window(appearance, &relay, Vec::new());
        notice(
            &mut lost,
            ToastKind::Error,
            &format!(
                "Didn’t Get “Old plan.pdf” from Studio\n{}",
                DropProblem::Expired.text()
            ),
            None,
        );
        save(&mut lost, "notice-lost");

        let mut bar = window(appearance, &relay, Vec::new());
        key(&mut bar, "cmd-l");
        type_text(&mut bar, "send file");
        save(&mut bar, "bar");
    }
    let _ = std::fs::remove_dir_all(plan.parent().expect("its folder"));
}

fn used_elsewhere(shot: &mut Shot, title: &str) {
    let profile = shot.host.store().snapshot().last_active_profile();
    let studio = RemoteTabs {
        device_id: "STUDIO".into(),
        name: "Studio".into(),
        kind: DeviceKind::Mac,
        tabs: vec![RemoteTab {
            url: "https://story.example/chapter-one".into(),
            title: title.into(),
        }],
        used_at: Some(ardia_state::store::now_ms() - 3 * MINUTE),
        takes_commands: true,
        ..RemoteTabs::default()
    };
    let mut status = status(folder("/Users/me/Dropbox/Gaz Sync"));
    status.engine.remote_tabs = [(profile, vec![studio])].into();
    shot.host.set_sync_status(status);
    shot.settle();
}

pub(super) fn shoot_continuing_from_a_device() {
    const LONG: &str = "The best of times, the worst of times, and everything in between";
    for appearance in ["light", "dark"] {
        let save = |shot: &mut Shot, name: &str| {
            shot.settle();
            shot.save(&format!("pick-up-{name}-{appearance}"), 0, 2000)
        };
        let look = SettingsPatch::new().set("appearance", appearance);
        let opened = |opens: &str| {
            let patch = look.clone().set("newTabOpens", opens);
            Shot::open(|host, _| {
                host.dispatch(Action::UpdateSettings {
                    patch,
                    from_sync: false,
                });
            })
        };
        let mut bar = opened("commandBar");
        used_elsewhere(&mut bar, "Chapter One");
        key(&mut bar, "cmd-t");
        save(&mut bar, "bar");

        for (name, title) in [("card", "Chapter One"), ("card-long", LONG)] {
            let mut page = opened("page");
            used_elsewhere(&mut page, title);
            key(&mut page, "cmd-t");
            save(&mut page, name);
        }
        let mut both = opened("page");
        both.host.stage(|staged| {
            staged.ntp_extras = Some(ardia_state::ntp_extras::NtpExtras {
                check_in: true,
                ..Default::default()
            });
        });
        used_elsewhere(&mut both, "Chapter One");
        key(&mut both, "cmd-t");
        std::thread::sleep(std::time::Duration::from_millis(1500));
        save(&mut both, "card-below-check-in");

        let mut told = opened("page");
        let kept = "Studio Kept a Tab Open\nMay have unsaved changes";
        notice(&mut told, ToastKind::Info, kept, None);
        save(&mut told, "notice-kept");

        let mut settings = Shot::settings(Pane::General, look.clone(), |host| {
            host.set_sync_status(status(folder("/Users/me/Dropbox/Gaz Sync")));
        });
        reveal(&mut settings, "setting:general.continueFromDevices");
        save(&mut settings, "settings");
    }
}
