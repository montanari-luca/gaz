use std::path::PathBuf;

use ardia_state::downloads::{Download, DownloadState};
use ardia_state::drops::{Contents, Parcel, Parcels, Stage};
use ardia_state::windows::{ToastKind, WindowKind};
use ardia_state::{Action, ProfileId, WindowId};
use gpui::{App, Context, Window};

use crate::host::UiHost;
use crate::host_data::SyncStatus;
use crate::msg::Msg;
use crate::popovers::context_menu::{MenuEntry, MenuItem};
use crate::primitives::icons::Icon;
use crate::sync_api::{SendTarget, SendTo, SyncState};
use crate::window::browser_window::BrowserWindowView;
use crate::window::overlay_layers::close_extension_popup;

mod recent;
mod sheet;
pub use sheet::{Ended, Load, SendSheet, ask};

pub const TITLE: &str = "Send to Device…";
pub const SEND_DOWNLOAD: &str = "sendDownload:";
pub const COPY_SENT_TEXT: &str = "copySentText:";
pub const ICON: &str = "paperplane";
const PREVIEW: usize = 120;
const REGULAR_WINDOW: &str = "Open a regular window to send to your devices";
const SETTINGS: &str = "openSettings:general";

pub fn one_line(text: &str) -> String {
    let mut words = text.split_whitespace();
    let mut shown = String::new();
    for word in words.by_ref() {
        if !shown.is_empty() {
            shown.push(' ');
        }
        shown.push_str(word);
        if shown.chars().count() > PREVIEW {
            break;
        }
    }
    if shown.chars().count() <= PREVIEW && words.next().is_none() {
        return shown;
    }
    let kept: String = shown.chars().take(PREVIEW).collect();
    format!("{}…", kept.trim_end())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub label: String,
    pub to: SendTo,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Held {
    Off,
    Alone,
    Older(String),
}

impl Held {
    pub fn text(&self) -> String {
        match self {
            Held::Off => crate::i18n::t(
                "Turn on Sync for this profile to send text and files to your other devices.",
            )
            .to_owned(),
            Held::Alone => crate::i18n::t(
                "No other device syncs this profile yet. Connect one in Settings › General › Sync.",
            )
            .to_owned(),
            Held::Older(names) => {
                crate::i18n::tf("Not available yet on {names}.", &[("names", names)])
            }
        }
    }

    pub fn is_settled_in_settings(&self) -> bool {
        !matches!(self, Held::Older(_))
    }
}

fn parcels<'a>(status: &'a SyncStatus, profile: &ProfileId) -> Option<&'a Parcels> {
    let is_running =
        status.enabled && status.device_id.is_some() && status.engine.state != SyncState::Locked;
    status.engine.parcels.get(profile).filter(|_| is_running)
}

fn targets<'a>(
    status: &'a SyncStatus,
    profile: &ProfileId,
    able: bool,
) -> impl Iterator<Item = &'a SendTarget> {
    let all = status.engine.send_targets.get(profile);
    all.into_iter()
        .flatten()
        .filter(move |device| device.takes_drops == able)
}

pub fn left_out(status: &SyncStatus, profile: &ProfileId) -> Option<String> {
    let unable = targets(status, profile, false);
    let names: Vec<&str> = unable.map(|device| device.name.as_str()).collect();
    (!names.is_empty()).then(|| names.join(", "))
}

pub fn held(status: &SyncStatus, profile: &ProfileId) -> Option<Held> {
    if parcels(status, profile).is_none() {
        return Some(Held::Off);
    }
    if targets(status, profile, true).next().is_some() {
        return None;
    }
    Some(left_out(status, profile).map_or(Held::Alone, Held::Older))
}

pub fn takes_text(status: &SyncStatus, profile: &ProfileId) -> bool {
    held(status, profile).is_none()
}

pub fn takes_files(status: &SyncStatus, profile: &ProfileId) -> bool {
    takes_text(status, profile) && parcels(status, profile).is_some_and(|all| all.takes_files)
}

pub fn places(status: &SyncStatus, profile: &ProfileId) -> Vec<Place> {
    let mut places: Vec<Place> = targets(status, profile, true)
        .map(|device| Place {
            label: device.name.clone(),
            to: SendTo::Device(device.id.clone()),
        })
        .collect();
    if places.len() > 1 {
        let everywhere = Place {
            label: crate::i18n::t("All Devices").to_owned(),
            to: SendTo::AllDevices,
        };
        places.insert(0, everywhere);
    }
    places
}

pub fn listed(status: &SyncStatus, profile: &ProfileId) -> Vec<Parcel> {
    parcels(status, profile).map_or_else(Vec::new, |all| all.items.clone())
}

pub fn is_over(parcel: &Parcel) -> bool {
    !matches!(parcel.stage, Stage::Moving { .. })
}

pub fn text_of(status: &SyncStatus, key: &str) -> Option<String> {
    let all = status.engine.parcels.values().flat_map(|all| &all.items);
    all.filter(|parcel| parcel.id == key)
        .find_map(|parcel| match &parcel.what {
            Contents::Text(text) => Some(text.to_string()),
            Contents::File { .. } => None,
        })
}

pub fn sends_download(download: &Download, window: &WindowId, host: &dyn UiHost) -> bool {
    let is_file = download.state == DownloadState::Finished && !download.path.is_empty();
    is_file && {
        let state = host.store().snapshot();
        let shown = state.window(window.as_str());
        shown.is_some_and(|window| takes_files(&host.sync_status(), &window.profile_id))
    }
}

pub fn download_entry(id: &str) -> MenuEntry {
    MenuItem::new("send", TITLE)
        .icon(Icon::PaperPlane)
        .msg(Msg::Command(format!("{SEND_DOWNLOAD}{id}").into()))
        .entry()
}

pub(crate) fn run_in(id: &WindowId, command: String, cx: &mut App) {
    let id = id.clone();
    cx.defer(move |cx| {
        let windows = cx.windows().into_iter();
        let mut browsers = windows.filter_map(|window| window.downcast::<BrowserWindowView>());
        let found =
            browsers.find(|browser| browser.read(cx).is_ok_and(|view| view.window_id == id));
        if let Some(browser) = found {
            let _ = browser.update(cx, |view, window, cx| {
                view.run_command(&command, window, cx);
            });
        }
    });
}

impl BrowserWindowView {
    fn sending_profile(&self) -> Option<ProfileId> {
        let window = self.state.window(self.window_id.as_str())?;
        let is_regular = window.kind == WindowKind::Main && !window.profile_id.is_incognito();
        is_regular.then(|| window.profile_id.clone())
    }

    fn say_sent(&self, message: &str, icon: &str) {
        let now = crate::sidebar::motion_clock::now_ms();
        let mut toast = crate::popovers::toast::toast(message, ToastKind::Info, None, now);
        toast.icon = Some(icon.to_owned());
        self.host.dispatch(Action::PushToast {
            window: self.window_id.clone(),
            toast,
        });
    }

    pub fn send_to_device(&mut self, load: Load, window: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = self.sending_profile() else {
            return self.say_sent(crate::i18n::t(REGULAR_WINDOW), ICON);
        };
        close_extension_popup(self.host.as_ref(), &self.window_id);
        let ended = ask(self.host.clone(), profile, load, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(ended) = ended.await else {
                return;
            };
            let _ = this.update_in(cx, |view, window, cx| match ended {
                Ended::Closed => {}
                Ended::Settings => view.run_command(SETTINGS, window, cx),
                Ended::Sent(device) => {
                    let sent = crate::i18n::tf("Sent to {device}", &[("device", &device)]);
                    view.say_sent(&sent, ICON);
                }
            });
        })
        .detach();
    }

    pub(crate) fn run_send_to_device(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(key) = id.strip_prefix(COPY_SENT_TEXT) {
            if let Some(text) = text_of(&self.host.sync_status(), key)
                && cx.write_to_clipboard(gpui::ClipboardItem::new_string(text))
            {
                let copied = crate::i18n::t("Copied Text");
                self.say_sent(copied, crate::popovers::toast::COPIED_ICON);
            }
            return true;
        }
        let Some(download) = id.strip_prefix(SEND_DOWNLOAD) else {
            return false;
        };
        let state = self.host.store().snapshot();
        if let Some(download) = state.downloads.get(download) {
            let file = PathBuf::from(&download.path);
            self.send_to_device(Load::File(file), window, cx);
        }
        true
    }
}
