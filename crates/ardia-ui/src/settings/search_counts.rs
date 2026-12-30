use gpui::Context;

use super::{SettingsWindowView, panes};

const SEARCH_SETTLE_MS: u64 = 600;

pub(super) fn note_search_typed(
    view: &mut SettingsWindowView,
    started: bool,
    cx: &mut Context<SettingsWindowView>,
) {
    let query = view.query.trim();
    if query.is_empty() {
        return;
    }
    if started {
        view.search_empty_noted = false;
        ardia_telemetry::counts::count("settings_searches");
    }
    let keys = panes::key_hits(view);
    if keys.is_empty()
        && query.chars().count() >= 2
        && panes::result_rows(view).is_empty()
        && !std::mem::replace(&mut view.search_empty_noted, true)
    {
        ardia_telemetry::counts::count("settings_searches_empty");
    }
    if !keys.is_empty() {
        count_when_settled(view, cx, "settings_search_key_searches", false);
    }
}

pub(crate) const KEYWORD_SETTLE_MS: u64 = 1000;

pub(super) fn count_keyword_find_when_settled(
    view: &mut SettingsWindowView,
    cx: &mut Context<SettingsWindowView>,
    found: bool,
) {
    view.keyword_settle = found.then(|| {
        cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(KEYWORD_SETTLE_MS))
                .await;
            ardia_telemetry::counts::count("shortcuts_keyword_finds");
        })
    });
}

pub(super) fn count_when_settled(
    view: &mut SettingsWindowView,
    cx: &mut Context<SettingsWindowView>,
    field: &'static str,
    empty: bool,
) {
    view.search_settle = Some(cx.spawn(async move |_, cx| {
        cx.background_executor()
            .timer(std::time::Duration::from_millis(SEARCH_SETTLE_MS))
            .await;
        ardia_telemetry::counts::count(field);
        if empty {
            ardia_telemetry::counts::count("shortcuts_key_searches_empty");
        }
    }));
}

pub(super) fn note_search_reveal(keyboard: bool, rank: usize, unshown: bool) {
    ardia_telemetry::counts::count(if keyboard {
        "settings_search_keyboard_reveals"
    } else {
        "settings_search_click_reveals"
    });
    ardia_telemetry::counts::count(match rank {
        0 => "settings_search_top_picks",
        1 | 2 => "settings_search_top3_picks",
        _ => "settings_search_lower_picks",
    });
    if unshown {
        ardia_telemetry::counts::count("settings_search_unshown_reveals");
    }
}
