use std::path::PathBuf;
use std::sync::Arc;

use ardia_state::ProfileId;
use ardia_state::downloads::{Download, DownloadState};
use ardia_state::drops::{Contents, DropProblem, MAX_TEXT_BYTES, Parcel, Parcels, Stage};
use ardia_state::ids::DownloadId;
use ardia_state::windows::{ToastKind, WindowKind};
use gpui::{ExternalPaths, FileDropEvent, TestAppContext, point, px};

use super::support::{Browser, OpenWindow as _};
use super::sync_sheets::on;
use crate::host_data::SyncStatus;
use crate::mock::HostCall;
use crate::popovers::context_menu::titles;
use crate::popovers::downloads::download_menu;
use crate::send_to_device::{
    COPY_SENT_TEXT, Held, Load, SEND_DOWNLOAD, TITLE, held, left_out, one_line, places,
    sends_download, takes_files, takes_text, text_of,
};
use crate::sync_api::{DeviceKind, SendTarget, SendTo, SyncAction, SyncAnswer, SyncState};

fn device(id: &str, name: &str, takes_drops: bool) -> SendTarget {
    SendTarget {
        id: id.into(),
        name: name.into(),
        kind: DeviceKind::Mac,
        opens_schedules: true,
        takes_drops,
        os: None,
    }
}

fn text(id: &str, words: &str) -> Parcel {
    Parcel {
        id: id.into(),
        to: Vec::new(),
        from: Some("Studio".into()),
        at: 0,
        what: Contents::Text(Arc::from(words)),
        stage: Stage::Here,
    }
}

fn file(id: &str, to: &[&str], path: Option<&str>, stage: Stage) -> Parcel {
    Parcel {
        id: id.into(),
        to: to.iter().map(|name| (*name).to_owned()).collect(),
        from: to.is_empty().then(|| "Studio".to_owned()),
        at: 0,
        what: Contents::File {
            name: "plan.pdf".into(),
            size: 2048,
            path: path.map(str::to_owned),
        },
        stage,
    }
}

fn synced(profile: &ProfileId, takes_files: bool, items: Vec<Parcel>) -> SyncStatus {
    let mut status = on(SyncState::Updated);
    status.device_id = Some("ME".into());
    let devices = vec![
        device("S", "Studio", true),
        device("PC", "Work PC", true),
        device("P", "Bea’s iPhone", false),
    ];
    status.engine.send_targets = [(profile.clone(), devices)].into();
    status.engine.parcels = [(profile.clone(), Parcels { takes_files, items })].into();
    status
}

fn home() -> ProfileId {
    ProfileId::default_profile()
}

fn with_devices(devices: Vec<SendTarget>) -> SyncStatus {
    let mut status = synced(&home(), true, Vec::new());
    status.engine.send_targets = [(home(), devices)].into();
    status
}

#[test]
fn only_devices_that_can_receive_are_offered_and_the_others_are_named() {
    let status = synced(&home(), true, Vec::new());
    let offered = |status: &SyncStatus| -> Vec<(String, SendTo)> {
        let all = places(status, &home()).into_iter();
        all.map(|place| (place.label, place.to)).collect()
    };
    let to = |id: &str| SendTo::Device(id.into());
    assert_eq!(
        offered(&status),
        [
            ("All Devices".into(), SendTo::AllDevices),
            ("Studio".into(), to("S")),
            ("Work PC".into(), to("PC")),
        ]
    );
    assert_eq!(left_out(&status, &home()).as_deref(), Some("Bea’s iPhone"));
    let one = with_devices(vec![device("S", "Studio", true)]);
    assert_eq!(offered(&one), [("Studio".into(), to("S"))]);
    assert_eq!(left_out(&one, &home()), None);
}

#[test]
fn it_says_why_nothing_can_be_sent() {
    let ready = synced(&home(), true, Vec::new());
    assert_eq!(held(&ready, &home()), None);
    assert_eq!(held(&ready, &ProfileId::new("other")), Some(Held::Off));
    let mut off = ready.clone();
    off.enabled = false;
    let mut locked = ready.clone();
    locked.engine.state = SyncState::Locked;
    let phone = with_devices(vec![device("P", "Bea’s iPhone", false)]);
    for (status, expected) in [
        (off, Held::Off),
        (locked, Held::Off),
        (with_devices(Vec::new()), Held::Alone),
        (phone, Held::Older("Bea’s iPhone".into())),
    ] {
        assert_eq!(held(&status, &home()), Some(expected));
        assert!(!takes_text(&status, &home()) && !takes_files(&status, &home()));
    }
    let folder = synced(&home(), false, Vec::new());
    assert!(takes_text(&folder, &home()));
    assert!(!takes_files(&folder, &home()));
}

#[test]
fn a_text_is_shown_as_one_short_line() {
    assert_eq!(one_line("  Milk,\n\n eggs "), "Milk, eggs");
    assert_eq!(one_line(" \n "), "");
    let exact = "a".repeat(120);
    assert_eq!(one_line(&exact), exact);
    for long in ["word ".repeat(400), "é".repeat(4000), format!("{exact} b")] {
        let shown = one_line(&long);
        assert!(shown.ends_with('…'), "{shown}");
        assert!(shown.chars().count() <= 121, "{shown}");
    }
}

struct Sheet {
    browser: Browser,
    profile: ProfileId,
}

impl Sheet {
    fn ready(cx: &mut TestAppContext, takes_files: bool, items: Vec<Parcel>) -> Sheet {
        let browser = Browser::open(cx);
        let profile = browser.profile();
        let status = synced(&profile, takes_files, items);
        browser.host.set_sync_status(status);
        Sheet { browser, profile }
    }

    fn open(cx: &mut TestAppContext, takes_files: bool, items: Vec<Parcel>) -> Sheet {
        let sheet = Sheet::ready(cx, takes_files, items);
        sheet.browser.run(cx, "sendToDevice");
        cx.run_until_parked();
        assert!(sheet.is_open(cx));
        sheet
    }

    fn is_open(&self, cx: &mut TestAppContext) -> bool {
        let mut visual = self.browser.visual(cx);
        visual.run_until_parked();
        visual.update(|window, _| window.has_active_prompt())
    }

    fn shows(&self, cx: &mut TestAppContext, selector: &'static str) -> bool {
        self.browser.redraw(cx);
        self.browser.bounds(cx, selector).is_some()
    }

    fn keys(&self, cx: &mut TestAppContext, keys: &str) {
        cx.simulate_keystrokes(self.browser.handle.into(), keys);
        cx.run_until_parked();
    }

    fn sent(&self) -> Vec<SyncAction> {
        self.browser.host.sync_actions()
    }

    fn drop_file(&self, cx: &mut TestAppContext, path: &PathBuf) {
        let mut visual = self.browser.visual(cx);
        let position = point(px(20.0), px(20.0));
        visual.simulate_event(FileDropEvent::Entered {
            position,
            paths: ExternalPaths([path.clone()].into_iter().collect()),
        });
        visual.simulate_event(FileDropEvent::Pending { position });
        visual.simulate_event(FileDropEvent::Submit { position });
        visual.run_until_parked();
    }

    fn toast(&self) -> (ToastKind, String) {
        let state = self.browser.state();
        let toasts = &state.windows[&self.browser.window].chrome.toasts;
        let toast = toasts.back().expect("a notice");
        (toast.kind, toast.message.clone())
    }
}

fn enter() -> &'static str {
    if cfg!(target_os = "macos") {
        "cmd-enter"
    } else {
        "ctrl-enter"
    }
}

#[gpui::test]
fn a_text_goes_to_the_chosen_device_and_the_sheet_closes(cx: &mut TestAppContext) {
    let sheet = Sheet::open(cx, true, Vec::new());
    sheet.keys(cx, enter());
    assert!(sheet.shows(cx, "send-problem"), "there is nothing to send");
    assert!(sheet.sent().is_empty());
    let words = "Milk,\neggs";
    cx.simulate_input(sheet.browser.handle.into(), words);
    cx.run_until_parked();
    assert!(!sheet.shows(cx, "send-problem"), "typing clears it");
    sheet
        .browser
        .host
        .queue_sync_answer(SyncAnswer::Sent(Ok(())));
    sheet.browser.click(cx, "send-go");
    let sent = sheet.sent();
    let [SyncAction::SendText { profile, text, to }] = &sent[..] else {
        panic!("{sent:?}");
    };
    assert_eq!((profile, text.as_str()), (&sheet.profile, words));
    assert_eq!(to, &SendTo::AllDevices);
    assert!(!sheet.is_open(cx));
    assert_eq!(
        sheet.toast(),
        (ToastKind::Info, "Sent to All Devices".into())
    );
}

#[gpui::test]
fn a_text_that_could_not_be_sent_stays_in_the_sheet_with_the_reason(cx: &mut TestAppContext) {
    let sheet = Sheet::open(cx, true, Vec::new());
    cx.simulate_input(sheet.browser.handle.into(), "hello");
    let problem = DropProblem::NotNow;
    sheet
        .browser
        .host
        .queue_sync_answer(SyncAnswer::Sent(Err(problem)));
    sheet.keys(cx, enter());
    assert!(sheet.is_open(cx));
    assert!(sheet.shows(cx, "send-problem"));
    sheet
        .browser
        .host
        .queue_sync_answer(SyncAnswer::Sent(Ok(())));
    sheet.keys(cx, enter());
    assert_eq!(sheet.sent().len(), 2, "the text was still there");
    assert!(!sheet.is_open(cx));
}

#[gpui::test]
fn a_dropped_file_goes_and_the_sheet_stays_to_show_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("a folder");
    let plan = dir.path().join("plan.pdf");
    std::fs::write(&plan, b"plan").expect("a file");
    let sheet = Sheet::open(cx, true, Vec::new());
    assert!(sheet.shows(cx, "send-text"));
    sheet.drop_file(cx, &plan);
    assert!(!sheet.shows(cx, "send-text"), "the file takes its place");
    sheet
        .browser
        .host
        .queue_sync_answer(SyncAnswer::Sent(Ok(())));
    sheet.keys(cx, "enter");
    let sent = sheet.sent();
    let [SyncAction::SendFile { path, to, .. }] = &sent[..] else {
        panic!("{sent:?}");
    };
    assert_eq!((path, to), (&plan, &SendTo::AllDevices));
    assert!(sheet.is_open(cx));
    assert!(sheet.shows(cx, "send-text"), "it takes the next one");
    assert!(!sheet.shows(cx, "send-recent"));
    let moving = Stage::Moving {
        done: 1,
        parts: 4,
        waits: None,
    };
    let going = file("b1", &["Studio"], None, moving);
    let status = synced(&sheet.profile, true, vec![going]);
    sheet.browser.host.set_sync_status(status);
    cx.run_until_parked();
    assert!(sheet.shows(cx, "send-recent"), "it is on its way");
    assert!(!sheet.shows(cx, "send-recent-clear"));
    sheet.browser.click(cx, "send-recent-act:b1");
    let sent = sheet.sent();
    assert!(
        matches!(sent.last(), Some(SyncAction::ForgetDrop { id: Some(id), .. }) if id == "b1"),
        "{sent:?}"
    );
}

#[gpui::test]
fn a_folder_is_refused_at_once_and_so_is_any_file_without_a_relay(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("a folder");
    let sheet = Sheet::open(cx, true, Vec::new());
    sheet.drop_file(cx, &dir.path().to_path_buf());
    assert!(sheet.shows(cx, "send-problem"));
    assert!(sheet.shows(cx, "send-text"));
    assert!(sheet.shows(cx, "send-choose-file"));

    let plan = dir.path().join("plan.pdf");
    std::fs::write(&plan, b"plan").expect("a file");
    let folder = Sheet::open(cx, false, Vec::new());
    assert!(!folder.shows(cx, "send-choose-file"));
    folder.drop_file(cx, &plan);
    assert!(folder.shows(cx, "send-problem"));
    assert!(folder.shows(cx, "send-text"));
    let long = "a".repeat(MAX_TEXT_BYTES + 1);
    folder.keys(cx, "escape");
    folder.browser.handle.with_view(cx, |view, window, cx| {
        view.send_to_device(Load::Text(long), window, cx);
    });
    cx.run_until_parked();
    folder.keys(cx, enter());
    assert!(folder.shows(cx, "send-problem"), "long text is a file");
    assert!(folder.sent().is_empty());
}

#[gpui::test]
fn what_arrived_can_be_copied_shown_and_cleared(cx: &mut TestAppContext) {
    let items = vec![
        text("drop:t", "Milk, eggs"),
        file("drop:f", &[], Some("/tmp/plan.pdf"), Stage::Here),
        file("drop:x", &[], None, Stage::Failed(DropProblem::Expired)),
    ];
    let sheet = Sheet::open(cx, true, items);
    sheet.browser.click(cx, "send-recent-act:drop:t");
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("Milk, eggs"));
    sheet.browser.click(cx, "send-recent-act:drop:f");
    let calls = sheet.browser.host.calls();
    assert!(
        calls
            .iter()
            .any(|call| matches!(call, HostCall::Reveal(path) if path == "/tmp/plan.pdf")),
        "{calls:?}"
    );
    sheet.browser.click(cx, "send-recent-clear");
    let sent = sheet.sent();
    assert!(
        matches!(&sent[..], [SyncAction::ForgetDrop { profile, id: None }] if *profile == sheet.profile),
        "{sent:?}"
    );
}

#[gpui::test]
fn escape_closes_the_sheet_and_sends_nothing(cx: &mut TestAppContext) {
    let sheet = Sheet::open(cx, true, Vec::new());
    cx.simulate_input(sheet.browser.handle.into(), "hello");
    sheet.keys(cx, "escape");
    assert!(!sheet.is_open(cx));
    assert!(sheet.sent().is_empty());
}

#[gpui::test]
fn the_notice_of_a_text_copies_all_of_it(cx: &mut TestAppContext) {
    let words = "line one\nline two ".repeat(40);
    let sheet = Sheet::ready(cx, true, vec![text("drop:t", &words)]);
    let status = synced(&home(), true, vec![text("drop:t", &words)]);
    assert_eq!(text_of(&status, "drop:t").as_deref(), Some(words.as_str()));
    assert_eq!(text_of(&status, "drop:u"), None);
    let command = format!("{COPY_SENT_TEXT}drop:t");
    sheet.browser.handle.with_view(cx, |view, window, cx| {
        view.run_command(&command, window, cx);
    });
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some(words.as_str()));
    assert_eq!(sheet.toast(), (ToastKind::Info, "Copied Text".into()));
}

fn download(state: DownloadState, path: &str) -> Download {
    let row = serde_json::json!({
        "id": "drop-1",
        "state": "finished",
        "filename": "plan.pdf",
        "path": path,
    });
    let mut download: Download = serde_json::from_value(row).expect("a download");
    download.id = DownloadId::new("drop-1");
    download.state = state;
    download
}

#[gpui::test]
fn a_finished_download_can_be_sent_while_files_can_go(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("a folder");
    let plan = dir.path().join("plan.pdf");
    std::fs::write(&plan, b"plan").expect("a file");
    let path = plan.to_string_lossy().into_owned();
    let sheet = Sheet::ready(cx, true, Vec::new());
    let done = download(DownloadState::Finished, &path);
    let window = &sheet.browser.window;
    let offers = |download: &Download| sends_download(download, window, &*sheet.browser.host);
    assert!(offers(&done));
    assert!(!offers(&download(DownloadState::Downloading, &path)));
    let has = |sends| {
        let titles = titles(&download_menu(&done, false, sends));
        titles.iter().any(|title| title == TITLE)
    };
    assert!(!has(false));
    sheet
        .browser
        .host
        .set_sync_status(synced(&sheet.profile, false, Vec::new()));
    assert!(!offers(&done), "a synced folder takes no files");
    sheet
        .browser
        .host
        .set_sync_status(synced(&sheet.profile, true, Vec::new()));

    sheet.browser.upsert_download(cx, done);
    let command = format!("{SEND_DOWNLOAD}drop-1");
    sheet.browser.handle.with_view(cx, |view, window, cx| {
        view.run_command(&command, window, cx);
    });
    cx.run_until_parked();
    assert!(sheet.is_open(cx));
    assert!(!sheet.shows(cx, "send-text"), "the file is already chosen");
}

#[gpui::test]
fn an_incognito_window_sends_nothing_and_says_so(cx: &mut TestAppContext) {
    let browser = Browser::open_kind(cx, WindowKind::Incognito, |_| {});
    browser.run(cx, "sendToDevice");
    cx.run_until_parked();
    let mut visual = browser.visual(cx);
    assert!(!visual.update(|window, _| window.has_active_prompt()));
    let state = browser.state();
    assert_eq!(state.windows[&browser.window].chrome.toasts.len(), 1);
}
