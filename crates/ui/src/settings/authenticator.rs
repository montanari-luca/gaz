use std::sync::Arc;

use gpui::{
    AnyElement, AppContext as _, Context, Entity, IntoElement, ParentElement, SharedString, Styled,
    Window, div, prelude::FluentBuilder,
};

use crate::authenticator::face::account_face;
use crate::authenticator::sheets::{AuthenticatorSheets, SheetKind};
use crate::authenticator::{
    AuthenticatorCall, AuthenticatorView, DeviceUnlock, DeviceUnlockState, Entry, LockAfter,
    OtherAuthenticator, Phase,
};
use crate::host::UiHost;
use crate::msg::Msg;
use crate::primitives::controls::{ButtonKind, PushButton, Toggle};
use crate::primitives::tokens::space;
use crate::scale::px;
use crate::settings::SettingsWindowView;
use crate::settings::automations::parts::{Choice, RowSpec, block, group, popup, section_header};
use crate::settings::panes::Block;
use crate::settings::rows::Pane;

pub const COMMAND: &str = "authenticator:";
pub const LOCK_AFTER_MENU: &str = "authenticator:lockAfterMenu";
const MENU_WIDTH: f32 = 120.;

const BLOCKS: &[&[&str]] = &[
    &["authenticator.codes"],
    &["authenticator.deviceUnlock", "authenticator.lockAfter"],
    &["authenticator.offers"],
    &["authenticator.import", "authenticator.export"],
    &[
        "authenticator.password",
        "authenticator.recoveryKey",
        "authenticator.erase",
    ],
];

pub fn block_index(id: &str) -> Option<usize> {
    BLOCKS.iter().position(|rows| rows.contains(&id))
}

fn is_set_up(shown: &AuthenticatorView) -> bool {
    matches!(shown.phase, Phase::Locked | Phase::Open)
}

pub fn stand_in<'a>(view: &SettingsWindowView, id: &'a str) -> &'a str {
    let shown = view.host.authenticator().unwrap_or_default();
    let set_up = is_set_up(&shown);
    match id {
        "authenticator.deviceUnlock" if set_up && shown.device.is_none() => {
            "authenticator.lockAfter"
        }
        _ if id.starts_with("authenticator.") && !set_up => "authenticator.codes",
        _ => id,
    }
}

pub(super) fn new_sheets(
    host: &Arc<dyn UiHost>,
    window: &mut Window,
    cx: &mut Context<SettingsWindowView>,
) -> Entity<AuthenticatorSheets> {
    let host = Arc::clone(host);
    cx.new(|cx| AuthenticatorSheets::new(host, String::new(), window, cx))
}

pub(super) fn open_wanted_sheet(
    view: &SettingsWindowView,
    pane: Pane,
    window: &mut Window,
    cx: &mut Context<SettingsWindowView>,
) {
    if pane == Pane::Authenticator {
        view.authenticator
            .update(cx, |sheets, cx| sheets.open_wanted(window, cx));
    }
}

pub(super) fn close_sheet_before(
    view: &SettingsWindowView,
    pane: Pane,
    cx: &mut Context<SettingsWindowView>,
) {
    if pane != Pane::Authenticator || !view.authenticator.read(cx).is_opening() {
        close_sheet(view, cx);
    }
}

pub(super) fn close_sheet(view: &SettingsWindowView, cx: &mut Context<SettingsWindowView>) {
    if view.authenticator.read(cx).is_open() {
        view.authenticator.update(cx, |sheets, cx| sheets.close(cx));
    }
}

pub(super) fn dismiss_sheet(
    view: &SettingsWindowView,
    cx: &mut Context<SettingsWindowView>,
) -> bool {
    let shown = view.authenticator.read(cx).is_open() && view.menu.is_none();
    if shown {
        view.authenticator
            .update(cx, |sheets, cx| sheets.dismiss(cx));
    }
    shown
}

fn command(verb: &str, argument: &str) -> Msg {
    Msg::Command(SharedString::from(format!("{COMMAND}{verb}:{argument}")))
}

fn button(
    view: &SettingsWindowView,
    id: &'static str,
    title: &'static str,
    kind: ButtonKind,
    msg: Msg,
) -> AnyElement {
    PushButton::new(id, title, &view.look.p)
        .selector(id)
        .kind(kind)
        .on_click(view.emit.click(msg))
        .into_any_element()
}

pub fn sheets(view: &SettingsWindowView) -> &Entity<AuthenticatorSheets> {
    &view.authenticator
}

pub fn run(
    view: &mut SettingsWindowView,
    id: &str,
    window: &mut Window,
    cx: &mut Context<SettingsWindowView>,
) {
    let Some((verb, argument)) = id
        .strip_prefix(COMMAND)
        .map(|rest| rest.split_once(':').unwrap_or((rest, "")))
    else {
        return;
    };
    let on = argument == "true";
    view.authenticator.update(cx, |sheets, cx| match verb {
        "open" => {
            if let Some(kind) = SheetKind::named(argument) {
                sheets.open(kind, window, cx);
            }
        }
        "edit" => sheets.edit(argument, window, cx),
        "lock" => sheets.lock(),
        "leaveOtherOut" => sheets.leave_other_out(window, cx),
        "device" => sheets.set(AuthenticatorCall::UseDevice(on), window, cx),
        "offers" => sheets.set(AuthenticatorCall::Offers(on), window, cx),
        "lockAfter" => {
            if let Ok(seconds) = argument.parse() {
                let after = LockAfter::of_seconds(seconds);
                sheets.set(AuthenticatorCall::LockAfter(after), window, cx);
            }
        }
        _ => {}
    });
    if verb == "lockAfter" {
        view.menu = None;
    }
    cx.notify();
}

pub fn blocks(view: &SettingsWindowView) -> Vec<Block> {
    let shown = view.host.authenticator().unwrap_or_default();
    let set_up = is_set_up(&shown);
    let mut sections = vec![codes(view, &shown)];
    let rest: [fn(&SettingsWindowView, &AuthenticatorView) -> AnyElement; 4] =
        [unlocking, websites, moving, safety];
    sections.extend(rest.map(|section| {
        match set_up {
            true => div()
                .mt(px(space::XXL))
                .child(section(view, &shown))
                .into_any_element(),
            false => div().into_any_element(),
        }
    }));
    BLOCKS
        .iter()
        .zip(sections)
        .map(|(rows, element)| block(rows.to_vec(), element))
        .collect()
}

fn state_row(view: &SettingsWindowView, shown: &AuthenticatorView) -> AnyElement {
    let open = |kind: SheetKind| command("open", kind.name());
    let row = RowSpec::new("authenticator.codes").anchor("authenticator.codes");
    let count = shown.entries.len();
    match shown.phase {
        Phase::Loading => row.title("Two-factor codes"),
        Phase::Missing => row
            .title("Two-factor codes")
            .description(Some(crate::i18n::t(
                "Gaz can make the codes sites ask for when you sign in, encrypted with a password only you know.",
            )))
            .control(button(
                view,
                "authenticator-set-up",
                "Set Up…",
                ButtonKind::Primary,
                open(SheetKind::Create),
            )),
        Phase::Damaged => row
            .title("Gaz can’t read your saved codes")
            .description(Some(crate::i18n::t(
                "The file that holds them is damaged. Put it back from a backup of your computer, or start over.",
            )))
            .control(button(
                view,
                "authenticator-start-over",
                "Start Over…",
                ButtonKind::Destructive,
                open(SheetKind::StartOver),
            )),
        Phase::TooNew => row
            .title("A newer version of Gaz saved your codes")
            .description(Some(crate::i18n::t("Update Gaz to open them."))),
        Phase::Locked => row
            .title("Locked")
            .description(Some(crate::i18n::t(
                "Unlock to see, add or change your codes.",
            )))
            .control(button(
                view,
                "authenticator-unlock",
                "Unlock…",
                ButtonKind::Primary,
                open(SheetKind::Unlock),
            )),
        Phase::Open => row
            .title_verbatim(match count {
                0 => crate::i18n::t("No codes yet").to_owned(),
                1 => crate::i18n::t("1 code").to_owned(),
                _ => crate::i18n::tf("{count} codes", &[("count", &count.to_string())]),
            })
            .description((shown.unreadable > 0).then(|| {
                crate::i18n::tf(
                    "Gaz can’t read {count} more. They stay saved in case a newer version can.",
                    &[("count", &shown.unreadable.to_string())],
                )
            }))
            .control(button(
                view,
                "authenticator-lock",
                "Lock",
                ButtonKind::Plain,
                command("lock", ""),
            ))
            .control(button(
                view,
                "authenticator-add",
                "Add Account…",
                ButtonKind::Plain,
                open(SheetKind::Add),
            )),
    }
    .render(view)
}

fn account_row(view: &SettingsWindowView, entry: &Entry) -> AnyElement {
    let sites = entry.sites.join(", ");
    let detail = [entry.name.as_str(), sites.as_str()]
        .into_iter()
        .filter(|part| !part.is_empty() && *part != entry.title)
        .collect::<Vec<_>>()
        .join(" · ");
    let profile = view.state.last_active_profile();
    RowSpec::new(format!("authenticator-account:{}", entry.id))
        .icon(account_face(
            view.host.as_ref(),
            Some(&profile),
            entry,
            &view.look.p,
        ))
        .title_verbatim(entry.title.clone())
        .description((!detail.is_empty()).then_some(detail))
        .control(
            PushButton::new(
                SharedString::from(format!("authenticator-edit:{}", entry.id)),
                "Edit…",
                &view.look.p,
            )
            .on_click(view.emit.click(command("edit", &entry.id))),
        )
        .render(view)
}

fn other_row(view: &SettingsWindowView, other: OtherAuthenticator) -> AnyElement {
    let words = match other.accounts {
        1 => crate::i18n::t(
            "It has 1 code under its own password. Combine them to use one password everywhere.",
        )
        .to_owned(),
        count => crate::i18n::tf(
            "It has {count} codes under its own password. Combine them to use one password everywhere.",
            &[("count", &count.to_string())],
        ),
    };
    RowSpec::new("authenticator-other")
        .title("Another device has its own authenticator")
        .description(Some(words))
        .control(button(
            view,
            "authenticator-leave-out",
            "Leave Out…",
            ButtonKind::Plain,
            command("leaveOtherOut", ""),
        ))
        .control(button(
            view,
            "authenticator-combine",
            "Combine…",
            ButtonKind::Primary,
            command("open", SheetKind::Combine.name()),
        ))
        .render(view)
}

fn codes(view: &SettingsWindowView, shown: &AuthenticatorView) -> AnyElement {
    let p = view.look.p;
    let other = shown.other.map(|other| other_row(view, other));
    let accounts = shown.entries.iter().map(|entry| account_row(view, entry));
    div()
        .child(section_header(
            view,
            None,
            "Codes",
            is_set_up(shown).then_some("Open them from the site panel, under Authenticator."),
        ))
        .child(group(
            &p,
            [state_row(view, shown)].into_iter().chain(other).collect(),
        ))
        .when(!shown.entries.is_empty(), |this| {
            this.child(
                div()
                    .mt(px(space::L))
                    .child(group(&p, accounts.collect::<Vec<_>>())),
            )
        })
        .into_any_element()
}

fn device_row(view: &SettingsWindowView, device: DeviceUnlock) -> AnyElement {
    let on = device.state == DeviceUnlockState::On;
    let words = match device.state {
        DeviceUnlockState::NotNow => crate::i18n::tf(
            "{name} isn’t available right now.",
            &[("name", device.name)],
        ),
        DeviceUnlockState::Changed => crate::i18n::tf(
            "{name} changed on this computer. Unlock with your password, then turn this on again.",
            &[("name", device.name)],
        ),
        _ => crate::i18n::t("Your password always works too.").to_owned(),
    };
    let title = crate::i18n::tf("Unlock with {name}", &[("name", device.name)]);
    let emit = view.emit.clone();
    RowSpec::new("authenticator.deviceUnlock")
        .anchor("authenticator.deviceUnlock")
        .title_verbatim(title.clone())
        .description(Some(words))
        .control(
            Toggle::new("authenticator-device", on, &view.look.p)
                .label(title)
                .on_toggle(move |on, window, cx| {
                    let turned = if on { "true" } else { "false" };
                    emit.send(command("device", turned), window, cx);
                }),
        )
        .render(view)
}

fn unlocking(view: &SettingsWindowView, shown: &AuthenticatorView) -> AnyElement {
    let choices = LockAfter::ALL
        .into_iter()
        .map(|after| {
            Choice::new(
                after.title(),
                after == shown.lock_after,
                command("lockAfter", &after.seconds().to_string()),
            )
        })
        .collect();
    let lock_after = RowSpec::new("authenticator.lockAfter")
        .anchor("authenticator.lockAfter")
        .title("Lock after")
        .description(Some(crate::i18n::t(
            "How long the codes stay open when you’re not using them.",
        )))
        .control(popup(
            view,
            (LOCK_AFTER_MENU, "Lock after"),
            MENU_WIDTH,
            false,
            choices,
        ))
        .render(view);
    let rows = shown
        .device
        .map(|device| device_row(view, device))
        .into_iter()
        .chain([lock_after])
        .collect();
    div()
        .child(section_header(view, None, "Unlocking", None))
        .child(group(&view.look.p, rows))
        .into_any_element()
}

fn websites(view: &SettingsWindowView, shown: &AuthenticatorView) -> AnyElement {
    let emit = view.emit.clone();
    let row = RowSpec::new("authenticator.offers")
        .anchor("authenticator.offers")
        .title("Offer codes on websites")
        .description(Some(crate::i18n::t(
            "When a site asks for a code, Gaz shows it under the box. One click fills it in.",
        )))
        .control(
            Toggle::new("authenticator-offers", shown.offers, &view.look.p)
                .label(crate::i18n::t("Offer codes on websites"))
                .on_toggle(move |on, window, cx| {
                    let turned = if on { "true" } else { "false" };
                    emit.send(command("offers", turned), window, cx);
                }),
        )
        .render(view);
    div()
        .child(section_header(view, None, "Websites", None))
        .child(group(&view.look.p, vec![row]))
        .into_any_element()
}

fn plain_row(
    view: &SettingsWindowView,
    id: &'static str,
    title: &'static str,
    words: &'static str,
    action: &'static str,
    kind: ButtonKind,
    sheet: SheetKind,
) -> AnyElement {
    RowSpec::new(id)
        .anchor(id)
        .title(title)
        .description(Some(crate::i18n::t(words)))
        .control(button(
            view,
            sheet.name(),
            action,
            kind,
            command("open", sheet.name()),
        ))
        .render(view)
}

fn moving(view: &SettingsWindowView, _: &AuthenticatorView) -> AnyElement {
    let rows = vec![
        plain_row(
            view,
            "authenticator.import",
            "Import codes",
            "From Google Authenticator, Apple Passwords, Aegis, 2FAS, Bitwarden, Ente or a Gaz backup.",
            "Import…",
            ButtonKind::Plain,
            SheetKind::Import,
        ),
        plain_row(
            view,
            "authenticator.export",
            "Export codes",
            "To an encrypted backup, Google Authenticator, Apple Passwords or another app.",
            "Export…",
            ButtonKind::Plain,
            SheetKind::Export,
        ),
    ];
    div()
        .child(section_header(view, None, "Import and export", None))
        .child(group(&view.look.p, rows))
        .into_any_element()
}

fn safety(view: &SettingsWindowView, _: &AuthenticatorView) -> AnyElement {
    let rows = vec![
        plain_row(
            view,
            "authenticator.password",
            "Authenticator password",
            "Only for your codes. It isn’t your computer’s password.",
            "Change…",
            ButtonKind::Plain,
            SheetKind::ChangePassword,
        ),
        plain_row(
            view,
            "authenticator.recoveryKey",
            "Recovery key",
            "The only way back in if you forget your password. A new one replaces the old one.",
            "New Key…",
            ButtonKind::Plain,
            SheetKind::NewRecoveryKey,
        ),
        plain_row(
            view,
            "authenticator.erase",
            "Delete all codes",
            "Deletes every code from this computer.",
            "Delete…",
            ButtonKind::Destructive,
            SheetKind::Erase,
        ),
    ];
    div()
        .child(section_header(view, None, "Password and recovery", None))
        .child(group(&view.look.p, rows))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::rows::{Pane, rows_for};

    #[test]
    fn every_authenticator_row_has_a_place_and_every_place_has_a_row() {
        let mut placed: Vec<&str> = BLOCKS.iter().copied().flatten().copied().collect();
        let mut listed: Vec<&str> = rows_for(Pane::Authenticator).map(|row| row.id).collect();
        placed.sort_unstable();
        listed.sort_unstable();
        assert_eq!(placed, listed);
        assert_eq!(block_index("authenticator.export"), Some(3));
        assert_eq!(block_index("general.sync"), None);
    }
}
