use std::time::Duration;

use ardia_state::{Interest, Subscription, TabId};
use ardia_sync::adapters::tabs::{Place, sendable_url};
use futures::FutureExt as _;
use futures::future::LocalBoxFuture;
use serde_json::{Value, json};

use crate::coordinator::AppCoordinator;
use crate::webkit::swap::scroll_from;

pub(crate) const READ_DEADLINE: Duration = Duration::from_millis(700);
const READ: &str = include_str!("../assets/keep-place/read.js");
const RESTORE: &str = include_str!("../assets/keep-place/restore.js");

pub(crate) struct Kept {
    url: String,
    place: Place,
    late: bool,
    trying: bool,
    again: bool,
    _watch: Subscription,
}

fn origin_of(url: &str) -> Option<String> {
    let origin = url::Url::parse(url).ok()?.origin();
    origin.is_tuple().then(|| origin.ascii_serialization())
}

fn place_from(answer: &Value) -> Option<Place> {
    let (_, scrolled) = scroll_from(answer).unwrap_or_default();
    Place::from_value(Some(&json!({
        "y": scrolled,
        "h": answer.get("h"),
        "s": answer.get("s"),
        "m": answer.get("m"),
    })))
}

fn restore_script(origin: &str, place: &Place, late: bool) -> String {
    let target = json!({
        "o": origin,
        "y": place.scrolled,
        "h": place.room,
        "s": place.line,
        "m": place.seconds,
        "l": late,
    });
    format!("{}({target});", RESTORE.trim_end())
}

#[cfg(test)]
pub(crate) fn shipped_scripts() -> [String; 2] {
    [
        READ.to_owned(),
        restore_script("https://example.com", &Place::default(), false),
    ]
}

impl AppCoordinator {
    pub(crate) fn read_place(&self, tab: &TabId) -> LocalBoxFuture<'static, Option<Place>> {
        let readable = self
            .store()
            .snapshot()
            .tab(tab.as_str())
            .is_some_and(|listed| !listed.is_incognito() && sendable_url(&listed.url));
        if !readable || !self.has_loaded_page(tab) {
            return futures::future::ready(None).boxed_local();
        }
        self.evaluate_page_within(tab, READ, READ_DEADLINE)
            .map(|answer| answer.as_ref().and_then(place_from))
            .boxed_local()
    }

    pub(crate) fn keep_place_in(&self, tab: &TabId, url: &str, place: &Place) {
        let me = self.weak();
        let watched = tab.clone();
        let watch = self
            .store()
            .subscribe(Interest::Tab(tab.clone()), move |update| {
                let settled = update
                    .state
                    .tab(watched.as_str())
                    .is_none_or(|listed| !listed.live.loading);
                if settled && let Some(app) = me.upgrade() {
                    let tab = watched.clone();
                    app.post(move |app| app.restore_place(&tab));
                }
            });
        let state = self.store().snapshot();
        let shown = state.tab(tab.as_str());
        let kept = Kept {
            url: url.to_owned(),
            place: place.clone(),
            late: shown.is_some_and(|tab| !tab.live.loading) && self.has_loaded_page(tab),
            trying: false,
            again: false,
            _watch: watch,
        };
        self.kept_places.lock().insert(tab.clone(), kept);
        self.restore_place(tab);
    }

    fn forget_place(&self, tab: &TabId) {
        let forgotten = self.kept_places.lock().remove(tab);
        drop(forgotten);
    }

    fn restore_place(&self, tab: &TabId) {
        let state = self.store().snapshot();
        let Some(listed) = state.tab(tab.as_str()) else {
            return self.forget_place(tab);
        };
        if listed.live.loading || !self.has_loaded_page(tab) {
            return;
        }
        let script = {
            let mut places = self.kept_places.lock();
            let Some(kept) = places.get_mut(tab) else {
                return;
            };
            match origin_of(&kept.url) {
                Some(origin) if origin_of(&listed.url).as_ref() == Some(&origin) => {
                    if kept.trying {
                        kept.again = true;
                        return;
                    }
                    kept.trying = true;
                    Some(restore_script(&origin, &kept.place, kept.late))
                }
                _ => None,
            }
        };
        let Some(script) = script else {
            return self.forget_place(tab);
        };
        let answer = self.evaluate_page(tab, &script);
        let me = self.weak();
        let tab = tab.clone();
        self.spawn(async move {
            let restored = answer.await == Some(Value::Bool(true));
            let Some(app) = me.upgrade() else {
                return;
            };
            if restored {
                return app.forget_place(&tab);
            }
            let again = app.kept_places.lock().get_mut(&tab).is_some_and(|kept| {
                kept.trying = false;
                std::mem::take(&mut kept.again)
            });
            if again {
                app.restore_place(&tab);
            }
        });
    }
}

#[cfg(test)]
mod tests;
