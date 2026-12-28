use std::sync::mpsc;

use ardia_state::TabId;
use ardia_sync::adapters::tabs::{Place, SentPage};
use ardia_ui::sync_api::SendTo;

use super::actions::ActionContext;
use super::ui_bridge::on_sync_thread;
use crate::coordinator::AppCoordinator;
use crate::kept_place::READ_DEADLINE;

fn place_of(context: &ActionContext, tab: &TabId) -> Option<Place> {
    let app = context.app.clone();
    let tab = tab.clone();
    let reading = context.host().on_main(READ_DEADLINE, move |_| {
        let app = app.upgrade()?;
        let (read, reading) = mpsc::sync_channel(1);
        let place = app.read_place(&tab);
        app.spawn(async move {
            let _ = read.send(place.await);
        });
        Some(reading)
    });
    reading??.recv_timeout(READ_DEADLINE).ok()?
}

pub fn send_tab(
    context: &ActionContext,
    tab: &TabId,
    to: &SendTo,
    checked_url: Option<&str>,
    still_wanted: impl FnOnce() -> bool,
) -> Vec<String> {
    let Some(mut page) = SentPage::of(&context.host().state(), tab) else {
        return Vec::new();
    };
    let targets = context.engine().published().view.send_targets;
    let taken = targets
        .get(&page.profile)
        .is_some_and(|devices| devices.iter().any(|device| to.takes(&device.id)));
    if !taken || checked_url.is_some_and(|url| url != page.url) {
        return Vec::new();
    }
    page.place = place_of(context, tab);
    let still_in = checked_url.is_some().then_some(tab);
    context
        .engine()
        .send_page_if(&page, to, still_in, still_wanted)
}

pub fn queue_tab(
    coordinator: &AppCoordinator,
    tab: TabId,
    to: SendTo,
    checked_url: String,
    still_wanted: impl FnOnce() -> bool + Send + 'static,
) -> futures::channel::oneshot::Receiver<Vec<String>> {
    let app = coordinator.weak();
    on_sync_thread(coordinator, Vec::new(), move |engine| {
        let context = ActionContext::new(engine.clone(), app);
        send_tab(&context, &tab, &to, Some(&checked_url), still_wanted)
    })
}
