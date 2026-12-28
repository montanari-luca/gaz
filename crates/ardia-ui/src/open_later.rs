use ardia_state::omnibox::Suggestion;
use ardia_state::omnibox::open_later::{Where, sentence};
use ardia_state::omnibox::url::{display_host, host_of};
use ardia_state::schedule::{PageToOpen, Scheduled, ScheduledPage, WallTime, next_time};
use ardia_state::tabs::Tab;
use ardia_state::windows::ToastKind;
use ardia_state::{Action, ProfileId, TabId};
use gpui::{Context, SharedString, Window};

use crate::host_data::SyncStatus;
use crate::msg::Msg;
use crate::platform_copy::COMPUTER_TITLE;
use crate::popovers::context_menu::{MenuEntry, MenuItem};
use crate::primitives::icons::Icon;
use crate::sync_api::{SyncAction, SyncAnswer, SyncState};
use crate::window::browser_window::BrowserWindowView;

mod sheet;
pub use sheet::{OpenLaterView, ask};

pub const MENU: &str = "syncOpenLater:";
pub const BAR: &str = "syncOpenAt:";
const MORNING: i64 = 9 * 60;
const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

pub fn now() -> WallTime {
    let now = chrono::Local::now();
    WallTime::at(now.timestamp_millis(), now.offset().local_minus_utc())
}

pub fn time_label(minute: i64) -> String {
    let (hour, minute) = (minute / 60, minute % 60);
    let twelve = if hour % 12 == 0 { 12 } else { hour % 12 };
    let half = if hour < 12 { "AM" } else { "PM" };
    format!("{twelve}:{minute:02} {half}")
}

pub fn day_label(day: i64, now: WallTime) -> String {
    let at = WallTime::on(day, 0);
    let weekday = usize::try_from(at.weekday()).unwrap_or(0);
    match day - now.day() {
        0 => return crate::i18n::t("Today").to_owned(),
        1 => return crate::i18n::t("Tomorrow").to_owned(),
        2..=6 => return crate::i18n::t(WEEKDAYS[weekday]).to_owned(),
        _ => {}
    }
    let (year, month, date) = at.date();
    let month = usize::try_from(month - 1).unwrap_or(0).min(11);
    let (month, date) = (crate::i18n::t(MONTHS[month]), date.to_string());
    if year == now.date().0 {
        return crate::i18n::tf("{month} {day}", &[("month", month), ("day", &date)]);
    }
    crate::i18n::tf(
        "{month} {day}, {year}",
        &[
            ("month", month),
            ("day", &date),
            ("year", &year.to_string()),
        ],
    )
}

pub fn when_label(opens: WallTime, now: WallTime) -> String {
    crate::i18n::tf(
        "{day} at {time}",
        &[
            ("day", &day_label(opens.day(), now)),
            ("time", &time_label(opens.minute())),
        ],
    )
}

pub fn takes_part(status: &SyncStatus, profile: &ProfileId) -> bool {
    status.enabled
        && status.device_id.is_some()
        && status.engine.state != SyncState::Locked
        && status.engine.scheduled.contains_key(profile)
}

pub fn is_web_page(tab: &Tab) -> bool {
    let lower = tab.url.to_ascii_lowercase();
    lower.starts_with("http:") || lower.starts_with("https:")
}

pub fn menu_entry(tab: &Tab) -> Option<MenuEntry> {
    is_web_page(tab).then(|| {
        MenuItem::new("openLater", "Open Later…")
            .icon(Icon::Clock)
            .msg(Msg::Command(SharedString::from(format!(
                "{MENU}{}",
                tab.id
            ))))
            .entry()
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub label: String,
    pub to: Option<Vec<String>>,
}

fn everywhere() -> Place {
    Place {
        label: crate::i18n::t("All Devices").to_owned(),
        to: None,
    }
}

fn here(device: &str) -> Place {
    let label = format!("This {COMPUTER_TITLE}");
    Place {
        label: crate::i18n::tr(&label).to_owned(),
        to: Some(vec![device.to_owned()]),
    }
}

pub fn places(status: &SyncStatus, profile: &ProfileId) -> Vec<Place> {
    let mut places = vec![everywhere()];
    places.extend(status.device_id.as_deref().map(here));
    let targets = status.engine.send_targets.get(profile);
    let able = targets.into_iter().flatten().filter(|d| d.opens_schedules);
    places.extend(able.map(|device| Place {
        label: device.name.clone(),
        to: Some(vec![device.id.clone()]),
    }));
    places
}

pub fn left_out(status: &SyncStatus, profile: &ProfileId) -> Option<String> {
    let targets = status.engine.send_targets.get(profile)?;
    let unable = targets.iter().filter(|device| !device.opens_schedules);
    let names: Vec<&str> = unable.map(|device| device.name.as_str()).collect();
    (!names.is_empty()).then(|| names.join(", "))
}

pub fn place_of(to: &Option<Vec<String>>, status: &SyncStatus, profile: &ProfileId) -> Place {
    if let Some(known) = places(status, profile)
        .into_iter()
        .find(|place| &place.to == to)
    {
        return known;
    }
    let name = |id: &String| {
        if status.device_id.as_ref() == Some(id) {
            return here(id).label;
        }
        let devices = &status.engine.devices;
        devices.iter().find(|device| &device.id == id).map_or_else(
            || crate::i18n::t("a removed device").to_owned(),
            |device| device.name.clone(),
        )
    };
    let ids = to.iter().flatten();
    Place {
        label: ids.map(name).collect::<Vec<_>>().join(", "),
        to: to.clone(),
    }
}

pub fn page_label(url: &str, title: &str) -> String {
    if !title.trim().is_empty() {
        return title.trim().to_owned();
    }
    display_host(&host_of(url))
}

pub fn still_to_come(status: &SyncStatus, now: WallTime) -> Vec<(ProfileId, ScheduledPage)> {
    let all = status.engine.scheduled.iter().flat_map(|(profile, pages)| {
        let ahead = pages.iter().filter(|page| page.page.opens > now);
        ahead.map(move |page| (profile.clone(), page.clone()))
    });
    let mut pages: Vec<_> = all.collect();
    pages.sort_by(|(_, a), (_, b)| (a.page.opens, &a.key).cmp(&(b.page.opens, &b.key)));
    pages
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub typed: String,
    pub row: Suggestion,
}

pub fn offer(
    typed: &str,
    profile: &ProfileId,
    now: WallTime,
    status: impl FnOnce() -> SyncStatus,
) -> Option<Offer> {
    let asked = sentence(typed)?;
    let opens = next_time(asked.day, asked.minute, now)?;
    let status = status();
    if !takes_part(&status, profile) {
        return None;
    }
    let place = match &asked.on {
        Where::Everywhere => everywhere(),
        Where::Here => here(status.device_id.as_deref()?),
        Where::Named(name) => {
            let named = |place: &Place| place.label.to_lowercase() == name.to_lowercase();
            let mut matches = places(&status, profile)
                .into_iter()
                .filter(|place| place.to.is_some() && named(place));
            let only = matches.next()?;
            matches.next().is_none().then_some(only)?
        }
    };
    let to = place
        .to
        .as_ref()
        .map_or_else(|| "*".to_owned(), |to| to.join(","));
    let page = page_label(&asked.url, "");
    let row = Suggestion::Action {
        id: format!("{BAR}{opens}|{to}|{}", asked.url),
        title: crate::i18n::tf(
            "Open {page} on {device}",
            &[("page", &page), ("device", &place.label)],
        ),
        hint: Some(when_label(opens, now)),
        icon: Some("clock".to_owned()),
    };
    Some(Offer {
        typed: typed.to_owned(),
        row,
    })
}

fn page_in(command: &str) -> Option<PageToOpen> {
    let mut parts = command.splitn(3, '|');
    let opens = WallTime::parse(parts.next()?)?;
    let to = match parts.next()? {
        "*" => None,
        ids => Some(ids.split(',').map(str::to_owned).collect()),
    };
    Some(PageToOpen {
        url: parts.next()?.to_owned(),
        title: String::new(),
        opens,
        to,
    })
}

pub fn draft(url: String, title: String, now: WallTime) -> PageToOpen {
    PageToOpen {
        url,
        title,
        opens: WallTime::on(now.day() + 1, MORNING),
        to: None,
    }
}

pub fn draft_of(page: &Scheduled) -> PageToOpen {
    PageToOpen {
        url: page.url.clone(),
        title: page.title.clone(),
        opens: page.opens,
        to: page.to.clone(),
    }
}

pub fn days_offered(chosen: WallTime, now: WallTime) -> Vec<i64> {
    let mut days: Vec<i64> = (0..14).map(|ahead| now.day() + ahead).collect();
    if chosen.since(now) > 0 && !days.contains(&chosen.day()) {
        days.push(chosen.day());
    }
    days
}

fn scheduled_message(page: &PageToOpen, status: &SyncStatus, profile: &ProfileId) -> String {
    let when = when_label(page.opens, now());
    let place = place_of(&page.to, status, profile).label;
    let name = page_label(&page.url, &page.title);
    let args = [("page", name.as_str()), ("device", place.as_str())];
    let second = match left_out(status, profile).filter(|_| page.to.is_none()) {
        Some(names) => {
            let [page, device] = args;
            crate::i18n::tf(
                "{page} on {device} except {names}",
                &[page, device, ("names", &names)],
            )
        }
        None => crate::i18n::tf("{page} on {device}", &args),
    };
    format!(
        "{}\n{second}",
        crate::i18n::tf("Opens {when}", &[("when", &when)])
    )
}

impl BrowserWindowView {
    fn schedule_profile(&self) -> Option<ProfileId> {
        let window = self.state.window(self.window_id.as_str())?;
        let is_main = window.kind == ardia_state::windows::WindowKind::Main;
        (is_main && !window.profile_id.is_incognito()).then(|| window.profile_id.clone())
    }

    pub(crate) fn offer_to_open_later(&self, typed: &str) -> Option<Offer> {
        offer(typed, &self.schedule_profile()?, now(), || {
            self.host.sync_status()
        })
    }

    pub(crate) fn run_open_later(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(command) = id.strip_prefix(BAR) {
            if let (Some(profile), Some(page)) = (self.schedule_profile(), page_in(command)) {
                self.schedule(profile, page, cx);
            }
            return true;
        }
        let Some(tab) = id.strip_prefix(MENU).map(TabId::new) else {
            return false;
        };
        let state = self.host.store().snapshot();
        let Some(tab) = state.tab(tab.as_str()).cloned() else {
            return true;
        };
        let profile = tab.profile_id.clone();
        let page = draft(tab.url.clone(), tab.display_title(), now());
        let answer = ask(self.host.clone(), &profile, page, false, window, cx);
        cx.spawn(async move |this, cx| {
            if let Ok(Some(page)) = answer.await {
                let _ = this.update(cx, |view, cx| view.schedule(profile, page, cx));
            }
        })
        .detach();
        true
    }

    fn schedule(&mut self, profile: ProfileId, page: PageToOpen, cx: &mut Context<Self>) {
        let message = scheduled_message(&page, &self.host.sync_status(), &profile);
        let reply = self.host.sync_action(SyncAction::OpenLater {
            profile,
            key: None,
            page,
        });
        cx.spawn(async move |this, cx| {
            let is_scheduled = matches!(reply.await, Ok(SyncAnswer::Flag(true)));
            let _ = this.update(cx, |view, _| {
                let (message, kind) = if is_scheduled {
                    (message, ToastKind::Info)
                } else {
                    let problem = crate::i18n::t("The page couldn’t be scheduled");
                    (problem.to_owned(), ToastKind::Error)
                };
                let now = crate::sidebar::motion_clock::now_ms();
                let mut toast = crate::popovers::toast::toast(&message, kind, None, now);
                toast.icon = is_scheduled.then(|| "clock".to_owned());
                view.host.dispatch(Action::PushToast {
                    window: view.window_id.clone(),
                    toast,
                });
            });
        })
        .detach();
    }
}
