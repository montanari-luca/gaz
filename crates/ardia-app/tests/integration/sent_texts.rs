use std::path::Path;

use ardia_app::sync_engine::{host::MainThread, ui_bridge};
use ardia_engine::{ContextMenuTarget, EngineEvent};
use ardia_state::ProfileId;
use ardia_state::actions::Action;
use ardia_state::downloads::DownloadState;
use ardia_state::drops::{Contents, DropNotice, DropProblem, Stage};
use ardia_state::windows::{Toast, ToastKind, WindowKind};
use ardia_ui::send_to_device::TITLE;
use ardia_ui::sync_api::{SendTo, SyncAction, SyncAnswer};
use serde_json::json;

use crate::control_areas::Rig;
use crate::control_sending::{Other, cycle, open, turn_on};

fn home() -> ProfileId {
    ProfileId::default_profile()
}

fn notices(rig: &Rig) -> Vec<Toast> {
    let state = rig.app.store().snapshot();
    let windows = state.windows.values();
    windows.flat_map(|w| w.chrome.toasts.clone()).collect()
}

fn ask(rig: &mut Rig, action: SyncAction) -> SyncAnswer {
    let mut asked = ui_bridge::action(&rig.app, action);
    rig.until("sync to answer", |_| asked.try_recv().ok().flatten())
}

fn paired(rig: &mut Rig) -> (tempfile::TempDir, Other) {
    let (folder, path) = turn_on(rig);
    let studio = Other::joining(rig, &path, "Studio");
    rig.until("the devices to know each other", |rig| {
        studio.engine.run_cycle_now(false, false);
        cycle(rig);
        let engine = ui_bridge::running(&rig.app)?;
        let able = |view: &ardia_ui::sync_api::SyncEngineView| {
            let targets = view.send_targets.get(&home());
            targets.is_some_and(|all| all.iter().any(|device| device.takes_drops))
        };
        (able(&engine.published().view) && able(&studio.engine.published().view)).then_some(())
    });
    (folder, studio)
}

#[test]
fn a_text_arrives_with_a_notice_and_one_from_here_reaches_the_other_device() {
    let mut rig = Rig::new();
    let (_folder, studio) = paired(&mut rig);
    open(&mut rig, WindowKind::Main, "https://page.example/");
    let sent = studio
        .engine
        .send_text(&home(), "Milk,\neggs", &SendTo::AllDevices);
    assert_eq!(sent, Ok(()));
    let notice = rig.until("the notice", |rig| {
        studio.engine.run_cycle_now(false, false);
        cycle(rig);
        let mut all = notices(rig).into_iter();
        all.find(|toast| toast.message == "Text from Studio\nMilk, eggs")
    });
    assert_eq!(notice.kind, ToastKind::Info);
    let action = notice.action.expect("a Copy button");
    let key = action.strip_prefix("copySentText:").expect("its key");
    let status = ardia_ui::UiHost::sync_status(&*rig.app);
    let kept = ardia_ui::send_to_device::text_of(&status, key);
    assert_eq!(kept.as_deref(), Some("Milk,\neggs"));

    let to = SendTo::AllDevices;
    let answer = ask(
        &mut rig,
        SyncAction::SendText {
            profile: home(),
            text: "from here".into(),
            to: to.clone(),
        },
    );
    assert!(matches!(answer, SyncAnswer::Sent(Ok(()))), "{answer:?}");
    rig.until("the other device to have it", |rig| {
        cycle(rig);
        studio.engine.run_cycle_now(false, false);
        let view = studio.engine.published().view;
        let items = &view.parcels.get(&home())?.items;
        let is_it =
            |what: &Contents| matches!(what, Contents::Text(text) if &**text == "from here");
        let mut here = items.iter().filter(|item| item.stage == Stage::Here);
        here.any(|item| is_it(&item.what)).then_some(())
    });

    let files = tempfile::tempdir().expect("a folder");
    let path = files.path().join("plan.pdf");
    std::fs::write(&path, b"plan").expect("a file");
    let answer = ask(
        &mut rig,
        SyncAction::SendFile {
            profile: home(),
            path,
            to,
        },
    );
    assert!(
        matches!(answer, SyncAnswer::Sent(Err(DropProblem::NeedsRelay))),
        "a synced folder takes no files: {answer:?}"
    );
    let forgotten = ask(
        &mut rig,
        SyncAction::ForgetDrop {
            profile: home(),
            id: None,
        },
    );
    assert!(matches!(forgotten, SyncAnswer::Flag(true)));
    let status = ardia_ui::UiHost::sync_status(&*rig.app);
    assert_eq!(ardia_ui::send_to_device::text_of(&status, key), None);
}

#[test]
fn selected_text_offers_to_go_to_a_device_only_while_one_can_take_it() {
    let mut rig = Rig::new();
    let page = open(&mut rig, WindowKind::Main, "https://page.example/");
    let page = ardia_state::TabId::new(page);
    let offers = |rig: &Rig, page: &ardia_state::TabId| {
        let tab = rig.app.engine_tab(page).expect("the page is in the engine");
        let selected = ContextMenuTarget::Selection("Milk, eggs".into());
        let items = rig.app.context_menu_items_for(tab, &selected);
        items.iter().any(|item| item.title == TITLE)
    };
    assert!(!offers(&rig, &page), "sync is off");
    let (_folder, _studio) = paired(&mut rig);
    assert!(offers(&rig, &page));
    let private = open(&mut rig, WindowKind::Incognito, "https://page.example/");
    assert!(!offers(&rig, &ardia_state::TabId::new(private)));
    let before = rig.app.store().snapshot().tabs.len();
    rig.engine.emit(EngineEvent::ContextMenuCommand {
        tab: rig.app.engine_tab(&page).expect("the page"),
        item: "ardia.sendToDevice".into(),
        text: "Milk, eggs".into(),
        modifiers: json!({}),
    });
    rig.app.pump();
    assert_eq!(rig.app.store().snapshot().tabs.len(), before);
}

fn received(rig: &mut Rig, id: &str, file: &Path) {
    let main: &dyn MainThread = &*rig.app;
    main.list_received_file(&home(), id, file, 4);
    let notice = DropNotice::File {
        from: Some("Studio".into()),
        name: "plan.pdf".into(),
        path: file.display().to_string(),
    };
    main.tell_of_drop(&home(), &notice);
    rig.app.pump();
}

#[test]
fn a_received_file_is_listed_in_downloads_and_never_opened() {
    let mut rig = Rig::new();
    open(&mut rig, WindowKind::Main, "https://page.example/");
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("plan.pdf");
    std::fs::write(&file, b"plan").expect("a file");
    let tabs = rig.app.store().snapshot().tabs.len();
    received(&mut rig, "0f9d2c7e-0000-4000-8000-000000000001", &file);
    let state = rig.app.store().snapshot();
    let row = state
        .downloads
        .get("drop-0f9d2c7e-0000-4000-8000-000000000001")
        .expect("a row in Downloads");
    assert_eq!(row.state, DownloadState::Finished);
    assert_eq!((row.filename.as_str(), row.total), ("plan.pdf", 4.0));
    assert!(row.file.is_some(), "it knows which file it is");
    let window = state.windows.keys().next().expect("a window").clone();
    assert!(ardia_state::downloads::download_visible_in(
        &state, row, &window
    ));
    assert_eq!(state.tabs.len(), tabs, "nothing opens");
    let notice = notices(&rig).pop().expect("a notice");
    assert_eq!(notice.message, "File from Studio\nplan.pdf");
    assert_eq!(notice.action, Some(format!("reveal:{}", file.display())));

    let id = row.id.to_string();
    let removed = rig.app.dispatch_action(Action::RemoveDownload { id });
    assert!(removed.is_ok(), "{removed:?}");
    assert!(rig.app.store().snapshot().downloads.is_empty());
    assert!(file.exists(), "only the row goes");
}
