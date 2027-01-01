use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::json;
use state::WindowId;
use ui::host::{CompanionPage, Filling};

use crate::plugins::folders::read_regular_capped;
use crate::plugins::official::discard;
use crate::plugins::v3::discovery::Found;
use crate::plugins::v3::host::{chrome, shortcuts};
use crate::plugins::v3::manager::{CLOSING, Manager, WorkGuard};
use crate::plugins::v3::official::{swap_in, unique_tag};

pub const ID: &str = "notes-chat";
const NEW_NOTE: &str = "notes-chat.new-note";
const NEW_CHAT: &str = "notes-chat.new-chat";
const NEW_READER: &str = "notes-chat.new-reader";
const LATEST_NOTE: &str = "notes-chat.latest-note";
const SUMMARIZE: &str = "notes-chat.summarize";
const NOT_READY: &str = "Try again, or turn it off and on in Settings › Plugins.";

macro_rules! bundled_files {
    ($($name:literal),+ $(,)?) => {
        &[$(($name, include_str!(concat!("../../../../../plugins/notes-chat/", $name)))),+]
    };
}

const FILES: &[(&str, &str)] = bundled_files![
    "plugin.json",
    "src/actions.tsx",
    "src/article.ts",
    "src/ask.ts",
    "src/assist.ts",
    "src/attach.ts",
    "src/backdrop.tsx",
    "src/chat.tsx",
    "src/context.ts",
    "src/hands.ts",
    "src/header.tsx",
    "src/keys.tsx",
    "src/labels.ts",
    "src/main.ts",
    "src/note.tsx",
    "src/office.ts",
    "src/parts.tsx",
    "src/providers.ts",
    "src/reader.tsx",
    "src/rows.ts",
    "src/scripts.ts",
    "src/session.ts",
    "src/settings.ts",
    "src/store.ts",
    "src/stream.ts",
    "src/synced.ts",
    "src/tools.ts",
    "src/transcript.ts",
    "src/web.ts",
    "src/wire.ts",
];

fn is_current(dir: &Path) -> bool {
    FILES.iter().all(|(name, text)| {
        read_regular_capped(&dir.join(name), text.len() as u64)
            .is_ok_and(|on_disk| on_disk == *text)
    })
}

fn write_to(stage: &Path) -> std::io::Result<()> {
    for (name, text) in FILES {
        let path = stage.join(name);
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(path, text)?;
    }
    Ok(())
}

fn leftovers(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let prefixes = [format!(".{ID}.previous-"), format!(".{ID}.staging-")];
    entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| prefixes.iter().any(|prefix| name.starts_with(prefix)))
        })
        .map(|entry| entry.path())
        .collect()
}

fn place(root: &Path) -> Result<(), String> {
    let target = root.join(ID);
    let linked = std::fs::symlink_metadata(&target).is_ok_and(|found| found.is_symlink());
    if !linked && !is_current(&target) {
        let stage = root.join(format!(".{ID}.staging-{}", unique_tag()));
        std::fs::create_dir_all(root)
            .and_then(|()| write_to(&stage))
            .map_err(|error| format!("Its files couldn't be saved ({error})."))
            .and_then(|()| swap_in(&stage, &target))
            .inspect_err(|_| discard(&stage))?;
    }
    for old in leftovers(root) {
        discard(&old);
    }
    Ok(())
}

impl Manager {
    fn bundled_root(&self) -> PathBuf {
        self.roots()[0].0.clone()
    }

    pub(in crate::plugins::v3::manager) fn repair_installed(&self) {
        crate::plugins::v3::official::interrupted::repair(
            &self.config.data_dir,
            &self.official_root(),
        );
        self.refresh_bundled();
    }

    pub(in crate::plugins::v3::manager) fn discover_at_launch(&self) {
        self.discover();
        self.approve_bundled();
    }

    pub(in crate::plugins::v3::manager) fn asks_for_access(&self, found: &Found) -> bool {
        found.id != ID || !is_current(&found.dir)
    }

    fn refresh_bundled(&self) {
        let root = self.bundled_root();
        if (root.join(ID).is_dir() || !leftovers(&root).is_empty())
            && let Err(problem) = place(&root)
        {
            log::warn!(target: "app::plugins::v3", "{ID} wasn't refreshed: {problem}");
        }
    }

    fn approve_bundled(&self) {
        let ours = self.bundled_root().join(ID);
        let Some(manifest) = self
            .manifest(ID)
            .filter(|_| self.folder(ID).as_ref() == Some(&ours) && is_current(&ours))
        else {
            return;
        };
        self.refresh_official_approval(ID, &manifest, true);
    }

    pub fn open_companion(self: &Arc<Self>, window: &WindowId, page: CompanionPage) {
        let guard = WorkGuard::enter(self);
        let window = window.clone();
        let started =
            crate::counted::thread_under("ardia-plugins-v3", crate::counted::token(), move || {
                let guard = guard;
                let manager = &guard.0;
                if let Err(problem) = manager.bring_companion(&window, page)
                    && !manager.closing()
                {
                    log::warn!(target: "app::plugins::v3", "{ID} didn't open: {problem}");
                    manager
                        .env
                        .toast("Notes & Chat couldn't open", problem.as_str());
                }
                manager.env.changed();
            });
        if let Err(problem) = started {
            log::warn!(target: "app::plugins::v3", "couldn't open {ID}: {problem}");
        }
    }

    pub fn companion_started(&self) -> bool {
        self.is_running(ID)
    }

    pub(super) fn bring_companion(
        self: &Arc<Self>,
        window: &WindowId,
        page: CompanionPage,
    ) -> Result<(), String> {
        if self.refuses_in_safe_mode() {
            return Err(crate::plugins::v3::safe_mode::SAFE_MODE_ON.to_owned());
        }
        if !self.is_running(ID) {
            {
                let _turn = self.folders().replace();
                let _serial = self.turn_unless_closing().ok_or(CLOSING)?;
                place(&self.bundled_root())?;
            }
            self.discover();
            let manifest = self.manifest(ID).ok_or(NOT_READY)?;
            self.write_book(|book| book.turn_on_with_access(&manifest))?;
            self.reconcile(ID)?;
        }
        let ctx = self.running(ID).ok_or(NOT_READY)?;
        let (command, tab) = match &page {
            CompanionPage::Note => (NEW_NOTE, None),
            CompanionPage::Chat => (NEW_CHAT, None),
            CompanionPage::Reader(tab) => (NEW_READER, Some(tab)),
            CompanionPage::Fill(pane, Filling::LatestNote) => (LATEST_NOTE, Some(pane)),
            CompanionPage::Fill(pane, Filling::Chat) => (NEW_CHAT, Some(pane)),
            CompanionPage::Fill(pane, Filling::Summary) => (SUMMARIZE, Some(pane)),
        };
        let mut payload = json!({ "command": command, "windowId": window.as_str() });
        if let Some(tab) = tab {
            payload["tabId"] = json!(tab.as_str());
        }
        let heard = ctx.emit(shortcuts::MODULE, shortcuts::FIRED, &payload)
            || ctx.emit(chrome::MODULE, chrome::COMMAND, &payload);
        heard.then_some(()).ok_or_else(|| NOT_READY.to_owned())
    }
}

#[cfg(test)]
#[path = "manager_bundled_tests.rs"]
mod tests;
