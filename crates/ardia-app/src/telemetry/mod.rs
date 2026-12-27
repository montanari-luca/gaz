use std::path::Path;
use std::sync::Arc;

use ardia_state::store::{BrowserStore, Interest, Subscription};
use ardia_state::{BrowserState, Topics};
use ardia_telemetry::{AppInfo, SharingSource, counts};
use parking_lot::Mutex;
use serde_json::{Map, Value, json};

pub use crate::platform::telemetry::{boot_time_ms, memory_gb, os_version};

pub const ENGINE_MATCHES: [&str; 4] = ["exact", "nearest", "local", "unknown"];

pub fn engine_match(recorded: Option<&str>) -> Option<&'static str> {
    ENGINE_MATCHES
        .into_iter()
        .find(|known| Some(*known) == recorded)
}

pub fn launch_props(recorded_engine_match: Option<&str>) -> Map<String, Value> {
    let mut props = Map::new();
    props.insert("memory_gb".into(), json!(memory_gb()));
    if let Some(matched) = engine_match(recorded_engine_match) {
        props.insert("engine_match".into(), json!(matched));
    }
    props
}

pub fn app_info(scratch: bool) -> AppInfo {
    AppInfo {
        app_version: crate::cli::current_app_version(),
        app_build: Some("gpui".to_owned()),
        os_version: os_version(),
        dev: cfg!(debug_assertions),
        isolated: scratch,
        engine_version: None,
        process_start: Some(ardia_telemetry::ids::now_ms()),
        boot_time: boot_time_ms(),
        ..AppInfo::default()
    }
}

pub fn started(coordinator: &Arc<crate::coordinator::AppCoordinator>) {
    let unclean = ardia_telemetry::client()
        .and_then(|client| client.session_start())
        .is_some_and(|session| session.previous == ardia_telemetry::PreviousSession::Unclean);
    crate::telemetry_events::start(coordinator, unclean);
    crate::engine_cli_counts::start(coordinator);
    ardia_state::telemetry_hooks::release_top_apps_sharing(capture_top_apps_sharing);
    show_watch_notice_when_a_window_is_open(coordinator.store());
    follow_watch_changes(coordinator);
}

static WATCH_FOLLOWER: Mutex<Option<std::sync::Weak<crate::coordinator::AppCoordinator>>> =
    Mutex::new(None);

fn follow_watch_changes(coordinator: &Arc<crate::coordinator::AppCoordinator>) {
    static LISTENING: std::sync::Once = std::sync::Once::new();
    *WATCH_FOLLOWER.lock() = Some(Arc::downgrade(coordinator));
    LISTENING.call_once(|| {
        ardia_telemetry::client::on_watch_change(|| {
            let Some(coordinator) = WATCH_FOLLOWER
                .lock()
                .as_ref()
                .and_then(|weak| weak.upgrade())
            else {
                return;
            };
            coordinator.post(|coordinator| {
                coordinator.refresh_settings_values(vec![
                    ardia_ui::settings::data::SettingsQuery::SavedInstallId,
                ]);
                show_watch_notice(coordinator.store());
            });
        });
    });
}

pub const WATCH_ENDED_TITLE: &str = "Sharing is off again";
static WATCH_NOTICE: Mutex<Option<Subscription>> = Mutex::new(None);

pub fn watch_ended_message(report: &str) -> String {
    format!("The 14 days you shared for {report} are over. Thanks for helping fix it.")
}

fn show_watch_notice_when_a_window_is_open(store: &Arc<BrowserStore>) {
    show_watch_notice(store);
    let watched = Arc::downgrade(store);
    let subscription = store.subscribe(
        Interest::Topics(Topics::FOCUS | Topics::WINDOWS),
        move |_| {
            if let Some(store) = watched.upgrade() {
                show_watch_notice(&store);
            }
        },
    );
    *WATCH_NOTICE.lock() = Some(subscription);
}

fn show_watch_notice(store: &BrowserStore) -> bool {
    static SHOWING: Mutex<()> = Mutex::new(());
    let _showing = SHOWING.lock();
    let Some(client) = ardia_telemetry::client() else {
        return false;
    };
    let Some(report) = client.saved_text("watchEndedNotice") else {
        return false;
    };
    let Some(window) = crate::menu_bridge::focused_window(&store.snapshot()) else {
        return false;
    };
    let now = ardia_state::store::now_ms();
    let toast = ardia_state::windows::Toast {
        id: ardia_ui::popovers::toast::next_toast_id(),
        kind: ardia_state::windows::ToastKind::Info,
        message: format!("{WATCH_ENDED_TITLE}\n{}", watch_ended_message(&report)),
        action: Some(ardia_ui::popovers::toast::open_settings_action("general")),
        icon: Some("checkmark.shield".to_owned()),
        created_at: now,
        expires_at: Some(now + ardia_ui::popovers::toast::TOAST_ACTION_MS),
    };
    if store
        .dispatch(ardia_state::Action::PushToast { window, toast })
        .is_err()
    {
        return false;
    }
    client.save_fields(Map::from_iter([(
        "watchEndedNotice".to_owned(),
        Value::Null,
    )]));
    true
}

fn capture_top_apps_sharing(
    event: &'static str,
    props: serde_json::Map<String, serde_json::Value>,
) {
    ardia_telemetry::capture(event, props);
}

pub fn shown(dir: &Path) -> Option<ardia_telemetry::choice::Shown> {
    ardia_telemetry::client()
        .filter(|client| client.data_dir() == dir)
        .map(|client| client.shown())
}

pub fn set_sharing(
    dir: &Path,
    on: bool,
    source: SharingSource,
    placement: Option<ardia_telemetry::AskPlacement>,
) -> bool {
    match ardia_telemetry::client().filter(|client| client.data_dir() == dir) {
        Some(client) => {
            client.set_sharing(on, source, placement);
            true
        }
        None => false,
    }
}

pub fn dismiss_ask(dir: &Path) -> bool {
    match ardia_telemetry::client().filter(|client| client.data_dir() == dir) {
        Some(client) => {
            client.dismiss_ask();
            true
        }
        None => false,
    }
}

pub fn replace_install_id(dir: &Path) -> Option<String> {
    ardia_telemetry::client()
        .filter(|client| client.data_dir() == dir)
        .map(|client| ardia_telemetry::reset_anonymous_id(&client))
}

pub fn session_ending_captures() {
    crate::telemetry_snapshot::session_ending();
    crate::telemetry_events::session_ending();
}

pub fn quit() {
    crate::telemetry_snapshot::session_ending();
    crate::telemetry_events::session_ending();
    ardia_telemetry::session_ending();
    ardia_telemetry::client::stop();
}

#[derive(Default)]
struct Seen {
    tabs: usize,
    windows: usize,
    full_screens: Vec<(String, bool)>,
    splits: Vec<String>,
}

pub fn watch_store(store: &BrowserStore) -> Subscription {
    let seen = Arc::new(Mutex::new(seen_of(&store.snapshot())));
    store.subscribe(
        Interest::Topics(Topics::TABS | Topics::WINDOWS | Topics::SPLITS),
        move |update| note_update(&mut seen.lock(), &update.state),
    )
}

fn seen_of(state: &BrowserState) -> Seen {
    Seen {
        tabs: state.tabs.len(),
        windows: state.windows.len(),
        full_screens: state
            .windows
            .iter()
            .map(|(id, w)| (id.as_str().to_owned(), w.is_full_screen()))
            .collect(),
        splits: state
            .splits
            .keys()
            .map(|id| id.as_str().to_owned())
            .collect(),
    }
}

fn note_update(seen: &mut Seen, state: &BrowserState) {
    let now = seen_of(state);
    counts::add("tabs_opened", now.tabs.saturating_sub(seen.tabs) as u64);
    counts::add(
        "windows_opened",
        now.windows.saturating_sub(seen.windows) as u64,
    );
    let entered = now
        .full_screens
        .iter()
        .filter(|(id, on)| {
            *on && seen
                .full_screens
                .iter()
                .any(|(was, before)| was == id && !before)
        })
        .count();
    counts::add("full_screens_entered", entered as u64);
    if ardia_telemetry::is_sharing() {
        for (id, split) in state.splits.iter() {
            if seen.splits.iter().any(|known| known == id.as_str()) {
                continue;
            }
            let mut props = Map::new();
            props.insert("panes".into(), json!(split.tab_ids().len()));
            props.insert(
                "orientation".into(),
                serde_json::to_value(split.orientation).unwrap_or(Value::Null),
            );
            ardia_telemetry::capture("split_view_opened", props);
        }
    }
    *seen = now;
}

#[cfg(test)]
pub(crate) mod test_client;
