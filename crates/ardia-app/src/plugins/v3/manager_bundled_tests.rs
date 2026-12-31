use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use ardia_state::windows::WindowKind;
use ardia_state::{BrowserStore, ProfileId, WindowId};
use ardia_sync::adapters::items::shelf::Items;
use ardia_ui::host::{CompanionPage, Filling};
use parking_lot::Mutex;
use serde_json::json;

use super::{FILES, ID, is_current, leftovers, place};
use crate::plugins::v3::host::storage::STORAGE_FOLDER;
use crate::plugins::v3::manager::{Manager, ManagerConfig};
use crate::plugins::v3::test_support::{StoreEnv, open_tab, open_window, profile_store};
use crate::plugins::v3::ui::{UiOp, UiSink};

const WAIT: Duration = Duration::from_secs(30);

fn source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../extras/plugins")
        .join(ID)
}

fn files_under(root: &Path, inside: &str, found: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(root.join(inside)).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        let path = if inside.is_empty() {
            name
        } else {
            format!("{inside}/{name}")
        };
        if entry.file_type().unwrap().is_dir() {
            files_under(root, &path, found);
        } else if !path.starts_with('.') {
            found.insert(path);
        }
    }
}

fn names(root: &Path) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    files_under(root, "", &mut found);
    found
}

fn carried() -> BTreeSet<String> {
    FILES.iter().map(|(name, _)| (*name).to_owned()).collect()
}

#[test]
fn the_app_carries_every_file_the_plugin_runs() {
    let mut written = names(&source());
    written.retain(|name| name != "README.md" && !name.starts_with("test/"));
    assert_eq!(written, carried());
}

#[test]
fn placing_it_writes_every_file_and_repairs_a_changed_copy() {
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join(ID);
    place(root.path()).unwrap();
    assert!(is_current(&target));
    assert_eq!(names(&target), carried());

    std::fs::write(target.join("src/main.ts"), "changed").unwrap();
    std::fs::write(target.join("src/old.ts"), "from an older version").unwrap();
    assert!(!is_current(&target));
    place(root.path()).unwrap();
    assert!(is_current(&target));
    assert_eq!(names(&target), carried());

    std::fs::create_dir_all(root.path().join(format!(".{ID}.staging-1/src"))).unwrap();
    std::fs::create_dir_all(root.path().join(format!(".{ID}.previous-2"))).unwrap();
    std::fs::create_dir_all(root.path().join(".another.previous-2")).unwrap();
    place(root.path()).unwrap();
    assert!(leftovers(root.path()).is_empty());
    assert!(root.path().join(".another.previous-2").is_dir());
}

#[cfg(unix)]
#[test]
fn a_linked_folder_someone_works_in_is_left_alone() {
    let root = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    std::fs::write(work.path().join("plugin.json"), "{}").unwrap();
    std::os::unix::fs::symlink(work.path(), root.path().join(ID)).unwrap();
    place(root.path()).unwrap();
    assert_eq!(
        names(work.path()),
        BTreeSet::from(["plugin.json".to_owned()])
    );
    assert!(root.path().join(ID).is_symlink());
}

#[derive(Default)]
struct Mounts {
    next: AtomicU64,
    keys: Mutex<Vec<String>>,
}

impl UiSink for Mounts {
    fn send(&self, op: UiOp) {
        if let UiOp::Slot(mount, reply) = op {
            self.keys.lock().extend(mount.key.clone());
            if let Some(reply) = reply {
                reply.resolve(json!(self.next.fetch_add(1, Ordering::Relaxed)));
            }
        }
    }
}

struct Bench {
    store: Arc<BrowserStore>,
    window: WindowId,
    mounts: Arc<Mounts>,
    toasts: Arc<Mutex<Vec<String>>>,
    manager: Arc<Manager>,
    data: tempfile::TempDir,
    config: tempfile::TempDir,
}

impl Bench {
    fn manager(&self) -> Arc<Manager> {
        started(
            &self.data,
            &self.config,
            &self.store,
            &self.mounts,
            &self.toasts,
        )
    }

    fn urls(&self) -> Vec<String> {
        let state = self.store.snapshot();
        state.tabs.values().map(|tab| tab.url.to_string()).collect()
    }

    fn wait_for(&self, what: &str, done: impl Fn() -> bool) {
        let end = Instant::now() + WAIT;
        while !done() {
            assert!(
                Instant::now() < end,
                "{what}: {:?} {:?}",
                self.urls(),
                self.mounts.keys.lock()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn started(
    data: &tempfile::TempDir,
    config: &tempfile::TempDir,
    store: &Arc<BrowserStore>,
    mounts: &Arc<Mounts>,
    toasts: &Arc<Mutex<Vec<String>>>,
) -> Arc<Manager> {
    Manager::new(
        ManagerConfig::isolated(data.path(), config.path(), true),
        Arc::new(StoreEnv {
            store: Arc::clone(store),
            toasts: Arc::clone(toasts),
            items: Some(Arc::new(Items::new(
                &data.path().join(STORAGE_FOLDER),
                "Desk",
            ))),
        }),
        Arc::clone(mounts) as Arc<dyn UiSink>,
    )
}

fn bench() -> Bench {
    let profile = ProfileId::new("p");
    let store = Arc::new(profile_store("companion", &profile));
    let window = open_window(&store, WindowKind::Main, Some(profile));
    open_tab(&store, window.clone(), "https://tea.example/");
    let (data, config) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mounts = Arc::new(Mounts::default());
    let toasts = Arc::default();
    Bench {
        manager: started(&data, &config, &store, &mounts, &toasts),
        store,
        window,
        mounts,
        toasts,
        data,
        config,
    }
}

fn beside(bench: &Bench, kind: &str) -> Option<String> {
    let state = bench.store.snapshot();
    state.tabs.values().find_map(|tab| {
        let page = tab
            .url
            .as_str()
            .strip_prefix(&format!("ardia://plugin/{ID}/"))?;
        let split = state.split_of(tab.id.as_str())?;
        (page.starts_with(kind) && split.pane_count() > 1).then(|| format!("{ID}/{page}"))
    })
}

#[test]
fn picking_note_or_chat_sets_the_plugin_up_and_opens_the_page_beside_the_tab() {
    let bench = bench();
    assert!(!bench.manager.is_running(ID));
    assert!(!bench.data.path().join("Plugins").join(ID).exists());

    bench
        .manager
        .bring_companion(&bench.window, CompanionPage::Note)
        .unwrap();
    bench.wait_for("a note opens", || beside(&bench, "note-").is_some());
    bench
        .manager
        .bring_companion(&bench.window, CompanionPage::Chat)
        .unwrap();
    bench.wait_for("a chat opens", || beside(&bench, "chat-1").is_some());
    let mut pages = bench.mounts.keys.lock().clone();
    pages.dedup();
    assert_eq!(
        pages,
        [
            beside(&bench, "note-").unwrap(),
            beside(&bench, "chat-").unwrap()
        ]
    );
    bench.wait_for("both tabs are named", || {
        let state = bench.store.snapshot();
        ["Untitled Note", "New Chat"].iter().all(|name| {
            state
                .tabs
                .values()
                .any(|tab| tab.custom_title.as_deref() == Some(*name) && tab.custom_icon.is_some())
        })
    });
    assert!(bench.manager.is_running(ID));
    assert!(bench.toasts.lock().is_empty(), "{:?}", bench.toasts.lock());
    bench.manager.shutdown();
}

#[test]
fn a_suggestion_fills_the_empty_pane_it_was_picked_in() {
    let bench = bench();
    let open_empty = || {
        let opened = bench.store.dispatch(ardia_state::Action::OpenSplitPane {
            window: bench.window.clone(),
            side: ardia_state::splits::SplitSide::Right,
            url: None,
        });
        opened.expect("a split");
        let state = bench.store.snapshot();
        let active = state.active_tab(bench.window.as_str()).expect("the pane");
        active.id.clone()
    };
    let shown = |pane: &ardia_state::TabId, kind: &str| {
        let state = bench.store.snapshot();
        let tab = state.tab(pane.as_str()).expect("the pane stays");
        tab.url.contains(kind) && state.split_of(pane.as_str()).is_some()
    };
    let pane = open_empty();
    let chat = CompanionPage::Fill(pane.clone(), Filling::Summary);
    bench.manager.bring_companion(&bench.window, chat).unwrap();
    bench.wait_for("the chat fills it", || shown(&pane, "/chat-1"));
    assert!(bench.manager.companion_started());
    let next = open_empty();
    let note = CompanionPage::Fill(next.clone(), Filling::LatestNote);
    bench.manager.bring_companion(&bench.window, note).unwrap();
    bench.wait_for("a note fills the next one", || shown(&next, "/note-"));
    assert!(bench.toasts.lock().is_empty(), "{:?}", bench.toasts.lock());
    bench.manager.shutdown();
}

#[test]
fn picking_reader_opens_one_beside_the_page_it_was_picked_for() {
    let bench = bench();
    let page = {
        let state = bench.store.snapshot();
        let mut tabs = state.tabs.values();
        let page = tabs.find(|tab| tab.url.as_str() == "https://tea.example/");
        page.expect("the page").id.clone()
    };
    let reader = CompanionPage::Reader(page);
    bench
        .manager
        .bring_companion(&bench.window, reader.clone())
        .unwrap();
    bench.wait_for("a reader opens", || beside(&bench, "reader-1").is_some());
    bench.wait_for("it is named", || {
        let state = bench.store.snapshot();
        state
            .tabs
            .values()
            .any(|tab| tab.url.as_str().ends_with("/reader-1") && tab.custom_icon.is_some())
    });
    bench
        .manager
        .bring_companion(&bench.window, reader)
        .unwrap();
    bench
        .manager
        .bring_companion(&bench.window, CompanionPage::Note)
        .unwrap();
    bench.wait_for("a note opens", || {
        bench.urls().iter().any(|url| url.contains("/note-"))
    });
    let readers = bench.urls();
    let readers = readers.iter().filter(|url| url.contains("/reader-"));
    assert_eq!(readers.count(), 1, "one reader a page");
    assert!(bench.toasts.lock().is_empty(), "{:?}", bench.toasts.lock());
    bench.manager.shutdown();
}

#[test]
fn a_later_launch_updates_the_plugin_and_keeps_it_on() {
    let bench = bench();
    bench
        .manager
        .bring_companion(&bench.window, CompanionPage::Note)
        .unwrap();
    bench.wait_for("a note opens", || beside(&bench, "note-").is_some());
    let note = beside(&bench, "note-").unwrap();
    bench.manager.shutdown();

    let placed = bench.data.path().join("Plugins").join(ID);
    let older = std::fs::read_to_string(placed.join("src/main.ts")).unwrap() + "\n";
    std::fs::write(placed.join("src/main.ts"), older).unwrap();
    bench.mounts.keys.lock().clear();
    let next = bench.manager();
    next.start();
    bench.wait_for("the open note is set up again", || {
        bench.mounts.keys.lock().contains(&note)
    });
    assert!(is_current(&placed));
    assert!(next.is_running(ID));
    next.shutdown();
}

#[test]
fn every_browser_method_the_chat_calls_by_name_answers_a_plugin() {
    let mut called = Vec::new();
    for (_, text) in FILES {
        for piece in text.split("call(\"").skip(1) {
            called.push(piece.split('"').next().unwrap_or_default());
        }
    }
    assert!(called.contains(&"tabs.hold") && called.contains(&"tabs.act"));
    for method in called {
        assert_eq!(
            crate::plugins::v3::host::browser::call_refusal(method),
            None,
            "{method}"
        );
    }
}
