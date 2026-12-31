use std::time::Duration;

use serde_json::{Value, json};

use super::kit::{failed, or_done, refused};
use super::table::{Done, SocketMethod, method};
use super::targets::tab_of;
use crate::coordinator::AppCoordinator;
use crate::page_world::{PageWorld, evaluate_in_world};
use crate::reader::{MAX_ARTICLE_BYTES, article_call, readable};

const DEADLINE: Duration = Duration::from_secs(10);
const MAX_TITLE_CHARS: usize = 500;
const MAX_BYLINE_CHARS: usize = 200;
const MAX_LANG_CHARS: usize = 35;
const MAX_MINUTES: u64 = 100_000;

const ARTICLE: PageWorld = PageWorld {
    name: "ardia-reader",
    deadline: DEADLINE,
};

pub const METHODS: &[SocketMethod] = &[method! {
    "tabs.article", false, Later(article) wait Some(Duration::from_secs(25)),
    "{ tab, url, article, title, byline, minutes, lang, dir, markdown, truncated }",
    "A tab's page as clean text to read: the article Reader finds, as Markdown with its links and pictures, or the page's plain text with article false when there is none. It doesn't change the page. Only for http, https and file pages",
    json!({ "type": "object", "properties": {
        "tab": { "type": "string" }
    }, "required": ["tab"], "additionalProperties": false })
}];

fn text(raw: &Value, key: &str, most: usize) -> String {
    raw.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(most)
        .collect()
}

fn read(tab: &str, url: &str, answer: &Value) -> Option<Value> {
    let raw: Value = serde_json::from_str(answer.as_str()?).ok()?;
    let markdown = raw.get("markdown")?.as_str()?;
    if markdown.len() > MAX_ARTICLE_BYTES {
        return None;
    }
    let flag = |key: &str| raw.get(key).and_then(Value::as_bool) == Some(true);
    Some(json!({
        "tab": tab,
        "url": url,
        "article": flag("article"),
        "title": text(&raw, "title", MAX_TITLE_CHARS),
        "byline": text(&raw, "byline", MAX_BYLINE_CHARS),
        "minutes": raw.get("minutes").and_then(Value::as_u64).unwrap_or(1).clamp(1, MAX_MINUTES),
        "lang": text(&raw, "lang", MAX_LANG_CHARS),
        "dir": if raw.get("dir").and_then(Value::as_str) == Some("rtl") { "rtl" } else { "ltr" },
        "markdown": markdown,
        "truncated": flag("truncated"),
    }))
}

fn article(c: &AppCoordinator, _connection: u64, params: Value, done: Done) {
    let state = c.store().snapshot();
    let tab = or_done!(tab_of(&state, params.get("tab")), done);
    let url = state
        .tab(tab.as_str())
        .map(|listed| listed.url.clone())
        .unwrap_or_default();
    if !readable(&url) {
        return done(Err(refused(format!(
            "Tab {tab} isn't a web page or a file, so there's nothing to read."
        ))));
    }
    let (Some(engine), Some(engine_tab)) = (c.engine(), c.engine_tab(&tab)) else {
        return done(Err(failed(format!("Tab {tab} has no page open."))));
    };
    let me = c.weak();
    c.spawn(async move {
        let (answer, _) =
            evaluate_in_world(engine.as_ref(), engine_tab, None, ARTICLE, &article_call()).await;
        let now = me.upgrade().and_then(|me| {
            me.store()
                .snapshot()
                .tab(tab.as_str())
                .map(|t| t.url.clone())
        });
        done(match answer {
            _ if now.as_deref() != Some(url.as_str()) => Err(failed(format!(
                "Tab {tab} went to another page while Gaz read it."
            ))),
            Some(answer) => read(tab.as_str(), &url, &answer)
                .ok_or_else(|| failed(format!("Gaz couldn't read the page in tab {tab}."))),
            None => Err(failed(format!("Gaz couldn't read the page in tab {tab}."))),
        });
    });
}

#[cfg(test)]
#[path = "article_tests.rs"]
mod tests;
