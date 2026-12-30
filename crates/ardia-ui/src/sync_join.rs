use std::sync::Arc;
use std::time::Duration;

use ardia_state::ProfileId;
use ardia_state::persistence::pin_guard::pin_census;
use gpui::{
    AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, Task, div, prelude::*,
};

use crate::host::UiHost;
use crate::host_data::SyncStatus;
use crate::look::Palette;
use crate::primitives::controls::{Checkbox, Notice, NoticeTone, spinner};
use crate::primitives::list::Row;
use crate::primitives::tokens::typography::TextRole;
use crate::primitives::tokens::{line_height, radius, space, type_size};
use crate::scale::px;
use crate::settings::panes::SYNC_TYPES;
use crate::sync_api::{Joining, SyncAction, SyncAnswer, relay_address, relay_name};

pub const POLL: Duration = Duration::from_millis(1500);
const NO_ANSWER: &str = "Gaz didn’t answer. Try again.";
const SPINNER: f32 = 14.;
const CODE_LINE: f32 = 1.2;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum JoinStep {
    #[default]
    Idle,
    Waiting,
    Code(String),
    Joined,
    Over(String),
}

impl JoinStep {
    pub fn is_live(&self) -> bool {
        matches!(self, JoinStep::Waiting | JoinStep::Code(_))
    }

    pub fn words(&self) -> (&'static str, &'static str) {
        match self {
            JoinStep::Idle | JoinStep::Joined => (
                "Connect to Your Other Device",
                "On the device that already syncs, open Gaz › Settings › General › Sync and choose Connect Another Device. Then enter the relay name shown there.",
            ),
            JoinStep::Waiting => (
                "Waiting for Your Other Device",
                "Keep Connect Another Device open there. A number appears on both devices in a moment.",
            ),
            JoinStep::Code(_) => (
                "Do the Numbers Match?",
                "Your other device shows a number next to this device’s name. If it’s this one, choose Approve there.",
            ),
            JoinStep::Over(_) => ("This Device Isn’t Connected Yet", ""),
        }
    }
}

pub struct Join {
    host: Arc<dyn UiHost>,
    location: Option<String>,
    step: JoinStep,
    asking: Option<Task<()>>,
}

impl Join {
    pub fn new(host: Arc<dyn UiHost>, cx: &mut Context<Self>) -> Self {
        cx.on_release(|join, _| join.leave()).detach();
        Join {
            host,
            location: None,
            step: JoinStep::Idle,
            asking: None,
        }
    }

    pub fn step(&self) -> &JoinStep {
        &self.step
    }

    pub fn location(&self) -> Option<&str> {
        self.location.as_deref()
    }

    pub fn ask(&mut self, location: String, cx: &mut Context<Self>) {
        self.leave();
        self.step = JoinStep::Waiting;
        self.location = Some(location.clone());
        let mut reply = self.host.sync_action(SyncAction::AskToJoin { location });
        self.asking = Some(cx.spawn(async move |this, cx| {
            loop {
                let answer = reply
                    .await
                    .unwrap_or_else(|_| SyncAnswer::Failed(NO_ANSWER.to_owned()));
                if !matches!(this.update(cx, |join, cx| join.hear(answer, cx)), Ok(true)) {
                    return;
                }
                cx.background_executor().timer(POLL).await;
                let Ok(next) = this.update(cx, |join, _| {
                    join.host.sync_action(SyncAction::JoinProgress)
                }) else {
                    return;
                };
                reply = next;
            }
        }));
        cx.notify();
    }

    pub fn leave(&mut self) {
        if self.asking.take().is_some() && self.step != JoinStep::Joined {
            drop(self.host.sync_action(SyncAction::StopJoining));
        }
        self.step = JoinStep::Idle;
    }

    fn hear(&mut self, answer: SyncAnswer, cx: &mut Context<Self>) -> bool {
        let step = match answer {
            SyncAnswer::Joining(Joining::Waiting) => JoinStep::Waiting,
            SyncAnswer::Joining(Joining::Code(code)) => JoinStep::Code(code),
            SyncAnswer::Joining(Joining::Joined) => JoinStep::Joined,
            SyncAnswer::Joining(Joining::Over(problem)) | SyncAnswer::Failed(problem) => {
                JoinStep::Over(problem)
            }
            _ => return true,
        };
        if self.step != step {
            self.step = step;
            cx.notify();
        }
        self.step.is_live()
    }
}

pub fn short_name(location: &str) -> Option<&str> {
    relay_address(location).map(relay_name)
}

pub fn spaced(code: &str) -> String {
    match code.split_at_checked(3) {
        Some((first, rest)) if !rest.is_empty() => format!("{first} {rest}"),
        _ => code.to_owned(),
    }
}

pub fn number(code: &str, size: f32, p: &Palette) -> gpui::Div {
    div()
        .flex_none()
        .font_family(crate::look::mono_font())
        .text_size(px(size))
        .line_height(px(size * CODE_LINE))
        .text_color(p.text)
        .child(SharedString::from(spaced(code)))
}

pub fn step_body(step: &JoinStep, p: &Palette) -> Option<AnyElement> {
    let well = || {
        div()
            .p(px(space::XL))
            .rounded(px(radius::card()))
            .bg(p.group_fill)
            .flex()
            .items_center()
            .justify_center()
    };
    Some(match step {
        JoinStep::Idle | JoinStep::Joined => return None,
        JoinStep::Waiting => well()
            .debug_selector(|| "sync-join-waiting".into())
            .child(spinner(SPINNER, p.text_secondary))
            .into_any_element(),
        JoinStep::Code(code) => well()
            .debug_selector(|| "sync-join-code".into())
            .child(number(code, type_size::hero(), p))
            .into_any_element(),
        JoinStep::Over(problem) => {
            Notice::new("sync-join-error", NoticeTone::Error, problem.clone(), p).into_any_element()
        }
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrival {
    pub key: &'static str,
    pub label: &'static str,
    pub count: Option<usize>,
}

pub fn is_arriving(status: &SyncStatus) -> bool {
    !status.enabled || status.joining || status.engine.first_sync
}

pub fn arrivals(host: &dyn UiHost, status: &SyncStatus) -> Vec<Arrival> {
    let state = host.store().snapshot();
    let synced: Vec<&ProfileId> = status
        .profiles
        .iter()
        .filter(|link| link.enabled && state.profiles.contains_key(&link.profile_id))
        .map(|link| &link.profile_id)
        .collect();
    let pins = || {
        let census = pin_census(&state);
        synced
            .iter()
            .filter_map(|id| census.get(*id))
            .map(|pins| pins.len())
            .sum()
    };
    let bookmarks = || {
        synced
            .iter()
            .map(|id| state.bookmarks_of(id).map(|tree| tree.rows().count()))
            .sum::<Option<usize>>()
    };
    let extensions = || {
        let list = host.extensions(state.main_window_for(None)?);
        let is_whole = list.loaded && synced.len() == 1 && list.profile.as_ref() == Some(synced[0]);
        is_whole.then(|| list.items.len())
    };
    let kinds = ["pinned", "bookmarks", "extensions", "settings"];
    let kinds = kinds.into_iter().filter_map(|key| {
        let (_, label) = SYNC_TYPES.into_iter().find(|(name, _)| *name == key)?;
        status.data_types.get(key).copied()?.then(|| Arrival {
            key,
            label,
            count: match key {
                "pinned" => Some(pins()),
                "bookmarks" => bookmarks(),
                "extensions" => extensions(),
                _ => None,
            },
        })
    });
    let profiles = Arrival {
        key: "profiles",
        label: "Profiles",
        count: Some(synced.len()),
    };
    std::iter::once(profiles).chain(kinds).collect()
}

pub fn arrival_list(host: &dyn UiHost, status: &SyncStatus, p: &Palette) -> AnyElement {
    let arriving = is_arriving(status);
    let mark = || {
        if arriving {
            spinner(SPINNER, p.text_secondary).into_any_element()
        } else {
            Checkbox::round_mark(true, true, p).into_any_element()
        }
    };
    let rows = arrivals(host, status).into_iter().map(|arrival| {
        let key = arrival.key;
        let count = arrival.count.filter(|count| *count > 0 || !arriving);
        Row::new(SharedString::from(format!("sync-arrival:{key}")), p)
            .title(arrival.label)
            .children(count.map(|count| {
                TextRole::Body
                    .apply(div())
                    .text_color(p.text_secondary)
                    .child(SharedString::from(count.to_string()))
            }))
            .child(
                div()
                    .debug_selector(move || format!("sync-arrival:{key}"))
                    .child(mark()),
            )
            .into_any_element()
    });
    let line = if arriving {
        "Your things are on their way. You can go on, and they keep coming in."
    } else {
        "This device is up to date, and stays in sync from now on."
    };
    div()
        .debug_selector(|| "sync-arrivals".into())
        .child(crate::primitives::list::group(p, rows))
        .child(
            div()
                .mt(px(space::M))
                .text_size(px(type_size::small()))
                .line_height(px(line_height::PROSE_SMALL))
                .text_color(p.text_secondary)
                .child(line),
        )
        .into_any_element()
}
