use std::collections::HashMap;

use ardia_engine::{EngineTabId, TabAction};
use ardia_state::TabId;
use futures::FutureExt as _;
use futures::channel::oneshot;
use futures::future::{LocalBoxFuture, join_all, ready};
use serde_json::{Value, json};

use crate::coordinator::AppCoordinator;
use crate::webkit::page;
use crate::webkit::services::{self, FrameAnswer};
use crate::webkit::site_data::with_deadline;
use crate::webkit::tabs::UNSAVED_DEADLINE;

pub(crate) const WORK: &str = "work";

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum LivePage {
    Engine(EngineTabId),
    WebKit(TabId),
}

type Frames = HashMap<String, bool>;

#[derive(Default)]
pub(super) struct PageWork {
    frames: HashMap<LivePage, Frames>,
    asked: HashMap<u64, oneshot::Sender<bool>>,
    last_asked: u64,
}

impl PageWork {
    fn ask(&mut self) -> (u64, oneshot::Receiver<bool>) {
        self.asked.retain(|_, answer| !answer.is_canceled());
        self.last_asked += 1;
        let (answer, reply) = oneshot::channel();
        self.asked.insert(self.last_asked, answer);
        (self.last_asked, reply)
    }
}

impl AppCoordinator {
    pub(crate) fn note_page_work(&self, page: LivePage, frame: &str, data: &Value) {
        let mut work = self.device_commands.work.lock();
        let answered = data.get("ask").and_then(Value::as_u64);
        if let Some(answer) = answered.and_then(|asked| work.asked.remove(&asked)) {
            let _ = answer.send(data.get("holds").and_then(Value::as_bool) != Some(false));
        } else if data.get("gone").is_some() {
            if let Some(frames) = work.frames.get_mut(&page) {
                frames.remove(frame);
            }
        } else if let Some(is_touched) = data.get("here").and_then(Value::as_bool) {
            if !work.frames.contains_key(&page) {
                work.frames.retain(|other, _| self.is_live(other));
            }
            let frames = work.frames.entry(page).or_default();
            frames.insert(frame.to_owned(), is_touched);
        }
    }

    pub(crate) fn page_work_left(&self, page: &LivePage) {
        self.device_commands.work.lock().frames.remove(page);
    }

    fn is_live(&self, page: &LivePage) -> bool {
        match page {
            LivePage::Engine(page) => self
                .engine()
                .is_some_and(|engine| engine.tab_info(*page).is_ok()),
            LivePage::WebKit(tab) => page::has(tab),
        }
    }

    fn frames_at_work(&self, page: &LivePage) -> Frames {
        let work = self.device_commands.work.lock();
        work.frames.get(page).cloned().unwrap_or_default()
    }

    pub(super) fn may_lose_typing(&self, tab: &TabId) -> LocalBoxFuture<'static, bool> {
        let replies = if page::has(tab) {
            self.ask_webkit_frames(tab)
        } else if let Some((page, engine)) = self.engine_tab(tab).zip(self.engine()) {
            let mut frames = self.frames_at_work(&LivePage::Engine(page));
            frames.retain(|frame, _| {
                let frame = frame.clone();
                engine.tab_action(page, TabAction::HasLiveFrame { frame }) != Ok(false)
            });
            let is_known = frames.values().any(|is_touched| *is_touched);
            if !is_known && self.engine_heard_typing(page) {
                return ready(true).boxed_local();
            }
            self.ask_engine_frames(page, frames)
        } else {
            return ready(false).boxed_local();
        };
        let any = join_all(replies).map(|held| held.into_iter().any(|held| held != Ok(false)));
        with_deadline(any, UNSAVED_DEADLINE, true).boxed_local()
    }

    fn ask_engine_frames(&self, page: EngineTabId, frames: Frames) -> Vec<oneshot::Receiver<bool>> {
        let Some(engine) = self.engine() else {
            return Vec::new();
        };
        let ask = |frame: String| {
            let (asked, reply) = self.device_commands.work.lock().ask();
            let question = json!({ "ask": asked }).to_string();
            if let Err(problem) = engine.call_frame(page, &frame, WORK, &question) {
                log::debug!("a frame couldn't be asked for unsaved work: {problem}");
            }
            reply
        };
        frames.into_keys().map(ask).collect()
    }

    fn ask_webkit_frames(&self, tab: &TabId) -> Vec<oneshot::Receiver<bool>> {
        let mut frames = self.frames_at_work(&LivePage::WebKit(tab.clone()));
        frames.insert(String::new(), false);
        let ask = |frame: String| {
            let (answer, reply) = oneshot::channel();
            let told = move |found: FrameAnswer| {
                let _ = answer.send(match found {
                    FrameAnswer::Gone => false,
                    FrameAnswer::Said(said) => said != Some(Value::Bool(false)),
                });
            };
            services::ask_frame(tab, Some(&frame), &services::ASK_WORK, Box::new(told));
            reply
        };
        frames.into_keys().map(ask).collect()
    }
}
