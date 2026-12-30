use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder,
};

use super::{Asking, AuthenticatorPanel, Page, SEARCH_FROM, parts};
use crate::authenticator::face::account_face;
use crate::authenticator::{AuthenticatorView, Entry, Phase, SheetKind};
use crate::look::Palette;
use crate::primitives::controls::{
    ButtonKind, IconButton, PushButton, progress_ring, search_field_box, section_label, separator,
    text_field,
};
use crate::primitives::fade_label::tabular_digits;
use crate::primitives::icons::{Icon, icon};
use crate::primitives::list::{ListRow, ListRowDensity, empty_line, wrapped_step};
use crate::primitives::text_input::focus_input;
use crate::primitives::tokens::typography::TextRole;
use crate::primitives::tokens::{space, type_size};
use crate::scale::px;
use ardia_theme::layout::panel;
use ardia_theme::tokens::icon_button;

const LIST_HEIGHT: f32 = 340.;
const ROW_HEIGHT: f32 = 44.;
const RING: f32 = 16.;
const HURRY: u32 = 5;

pub fn matching(entries: &[Entry], words: &str) -> Vec<Entry> {
    let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    entries
        .iter()
        .filter(|entry| {
            let mut text = format!("{} {}", entry.title, entry.name).to_lowercase();
            for site in &entry.sites {
                text.push(' ');
                text.push_str(site);
            }
            words.iter().all(|word| text.contains(word.as_str()))
        })
        .cloned()
        .collect()
}

pub fn arranged(entries: Vec<Entry>, here: &[String]) -> (Vec<Entry>, Vec<Entry>) {
    let (mut first, rest): (Vec<_>, Vec<_>) = entries
        .into_iter()
        .partition(|entry| here.contains(&entry.id));
    first.sort_by_key(|entry| here.iter().position(|id| *id == entry.id));
    (first, rest)
}

fn spoken_name(entry: &Entry) -> String {
    match entry.name.is_empty() || entry.name == entry.title {
        true => entry.title.clone(),
        false => format!("{}, {}", entry.title, entry.name),
    }
}

impl AuthenticatorPanel {
    fn listed(&self, view: &AuthenticatorView, cx: &gpui::App) -> (Vec<Entry>, Vec<Entry>) {
        let words = match view.entries.len() >= SEARCH_FROM {
            true => self.search.read(cx).text().to_owned(),
            false => String::new(),
        };
        arranged(matching(&view.entries, &words), &self.here)
    }

    pub(super) fn move_pick(&mut self, step: i32, cx: &mut Context<Self>) {
        let (first, rest) = self.listed(&self.view(), cx);
        let count = first.len() + rest.len();
        if let Some(next) = wrapped_step(Some(self.picked), count, step) {
            self.picked = next;
            self.scroll.scroll_to_item(next);
            cx.notify();
        }
    }

    pub(super) fn copy_picked(&mut self, cx: &mut Context<Self>) {
        let (first, rest) = self.listed(&self.view(), cx);
        let picked = first.iter().chain(&rest).nth(self.picked);
        if let Some(id) = picked.map(|entry| entry.id.clone()) {
            self.copy(&id, cx);
        }
    }

    pub(super) fn set_up(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let start = PushButton::new("authenticator-set-up", "Set Up…", p)
            .selector("authenticator-set-up")
            .kind(ButtonKind::Primary)
            .on_click(cx.listener(|view, _, window, cx| {
                view.open_settings(Some(SheetKind::Create), window, cx)
            }));
        div()
            .child(parts::header("Authenticator", None, Vec::new(), p))
            .child(
                parts::padded()
                    .child(parts::text(
                        "Keep your two-factor codes in Gaz, encrypted with a password only you know.",
                        p,
                    ))
                    .child(div().flex().child(start)),
            )
            .into_any_element()
    }

    pub(super) fn unusable(&self, phase: Phase, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let words = match phase {
            Phase::TooNew => "A newer version of Gaz saved your codes. Update Gaz to open them.",
            _ => "Gaz can’t read your saved codes. Settings shows what you can do.",
        };
        let settings = PushButton::new("authenticator-settings", "Open Settings", p)
            .selector("authenticator-settings")
            .on_click(cx.listener(|view, _, window, cx| view.open_settings(None, window, cx)));
        div()
            .child(parts::header("Authenticator", None, Vec::new(), p))
            .child(
                parts::padded()
                    .child(parts::text(words, p))
                    .child(div().flex().child(settings)),
            )
            .into_any_element()
    }

    pub(super) fn locked(
        &self,
        view: &AuthenticatorView,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let typed = !self.password.read(cx).text().is_empty();
        let unlock = PushButton::new("authenticator-unlock", "Unlock", p)
            .selector("authenticator-unlock")
            .kind(ButtonKind::Primary)
            .loading(self.asking == Some(Asking::Password))
            .disabled(!typed)
            .on_click(cx.listener(|view, _, window, cx| view.unlock(window, cx)));
        let device = view.device_opens().map(|name| {
            PushButton::new(
                "authenticator-device",
                crate::i18n::tf("Use {name}", &[("name", name)]),
                p,
            )
            .selector("authenticator-device")
            .loading(self.asking == Some(Asking::Device))
            .on_click(cx.listener(|view, _, window, cx| view.unlock_with_device(window, cx)))
        });
        let forgot = PushButton::new("authenticator-forgot", "Forgot password?", p)
            .selector("authenticator-forgot")
            .kind(ButtonKind::Link)
            .on_click(cx.listener(|view, _, window, cx| {
                view.open_settings(Some(SheetKind::Recover), window, cx)
            }));
        div()
            .child(parts::header(
                "Authenticator is locked",
                None,
                Vec::new(),
                p,
            ))
            .child(
                parts::padded()
                    .child(text_field(&self.password, p, self.problem.is_some()))
                    .children(parts::problem(self.problem.as_ref(), p))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::M))
                            .child(forgot)
                            .child(div().flex_1())
                            .children(device)
                            .child(unlock),
                    ),
            )
            .into_any_element()
    }

    fn header_buttons(&self, p: &Palette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let add = IconButton::new("authenticator-add", Icon::Plus, p)
            .selector("authenticator-add")
            .size(icon_button::L)
            .tooltip(crate::i18n::t("Add Account"), p)
            .on_click(cx.listener(|view, _, window, cx| {
                view.host.authenticator_used();
                view.page = Page::Adding;
                view.problem = None;
                focus_input(&view.issuer, window, cx);
                cx.notify();
            }));
        let lock = IconButton::new("authenticator-lock", Icon::Lock, p)
            .selector("authenticator-lock")
            .size(icon_button::L)
            .tooltip(crate::i18n::t("Lock"), p)
            .on_click(cx.listener(|view, _, _, _| view.host.lock_authenticator()));
        vec![add.into_any_element(), lock.into_any_element()]
    }

    pub(super) fn codes(
        &self,
        view: &AuthenticatorView,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (first, rest) = self.listed(view, cx);
        let empty = first.is_empty() && rest.is_empty();
        let searching = view.entries.len() >= SEARCH_FROM;
        let split = first.len();
        let mut rows = Vec::with_capacity(split + rest.len());
        for (at, entry) in first.iter().chain(&rest).enumerate() {
            let label = match at {
                0 if split > 0 => Some("This site"),
                _ if at == split && split > 0 => Some("Other codes"),
                _ => None,
            };
            let row = self.code_row(entry, searching && at == self.picked, p, cx);
            rows.push(
                div()
                    .children(label.map(|label| section_label(label, p)))
                    .child(row),
            );
        }
        let none = match view.entries.is_empty() {
            true => "No codes yet",
            false => "No matches",
        };
        div()
            .child(parts::header(
                "Authenticator",
                None,
                self.header_buttons(p, cx),
                p,
            ))
            .when(searching, |this| {
                this.child(
                    div()
                        .px(px(panel::INSET))
                        .pb(px(space::M))
                        .child(search_field_box(&self.search, p)),
                )
            })
            .child(
                div()
                    .id("authenticator-codes")
                    .debug_selector(|| "authenticator-codes".into())
                    .max_h(px(LIST_HEIGHT))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .px(px(panel::ROW_INSET))
                    .pb(px(panel::ROW_INSET))
                    .flex()
                    .flex_col()
                    .when(empty, |this| {
                        this.child(empty_line(crate::i18n::t(none), p))
                    })
                    .children(rows),
            )
            .child(separator(p))
            .child(self.footer(view, p, cx))
            .into_any_element()
    }

    fn footer_row(
        &self,
        id: &'static str,
        glyph: Icon,
        title: &'static str,
        sheet: Option<SheetKind>,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> ListRow {
        ListRow::new(id, p)
            .density(ListRowDensity::Panel)
            .height(panel::ROW_HEIGHT)
            .label(crate::i18n::t(title))
            .on_click(cx.listener(move |view, _, window, cx| view.open_settings(sheet, window, cx)))
            .child(icon(glyph, panel::ICON_SIZE, p.icon))
            .child(crate::i18n::t(title))
    }

    fn footer(&self, view: &AuthenticatorView, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let import = view.entries.is_empty().then(|| {
            self.footer_row(
                "authenticator-import",
                Icon::Save,
                "Import from Another App…",
                Some(SheetKind::Import),
                p,
                cx,
            )
        });
        div()
            .p(px(panel::ROW_INSET))
            .text_size(px(type_size::body()))
            .children(import)
            .child(self.footer_row(
                "authenticator-open-settings",
                Icon::Gear,
                "Authenticator Settings…",
                None,
                p,
                cx,
            ))
            .into_any_element()
    }

    fn code_row(
        &self,
        entry: &Entry,
        picked: bool,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = entry.id.clone();
        let detail = (entry.name != entry.title && !entry.name.is_empty())
            .then(|| SharedString::from(entry.name.clone()));
        let spoken = crate::i18n::tf(
            "Copy the code for {account}",
            &[("account", &spoken_name(entry))],
        );
        let names = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                TextRole::Body
                    .apply(div())
                    .truncate()
                    .text_color(p.text)
                    .child(entry.title.clone()),
            )
            .children(detail.map(|detail| {
                TextRole::Caption
                    .apply(div())
                    .truncate()
                    .text_color(p.text_secondary)
                    .child(detail)
            }));
        let key = SharedString::from(format!("authenticator-code:{}", entry.id));
        let selector = key.to_string();
        let state = self.host.store().snapshot();
        let profile = state
            .window(self.window_id.as_str())
            .map(|window| &window.profile_id);
        div()
            .debug_selector(move || selector)
            .child(
                ListRow::new(gpui::ElementId::Name(key), p)
                    .density(ListRowDensity::Panel)
                    .height(ROW_HEIGHT)
                    .selected(picked)
                    .label(spoken)
                    .on_click(cx.listener(move |view, _, _, cx| view.copy(&id, cx)))
                    .child(account_face(self.host.as_ref(), profile, entry, p))
                    .child(names)
                    .children(self.shown_code(entry, p)),
            )
            .into_any_element()
    }

    fn shown_code(&self, entry: &Entry, p: &Palette) -> Option<AnyElement> {
        let code = self.host.authenticator_code(&entry.id)?;
        let hurry = code.remaining <= HURRY;
        let left = code.remaining as f32 / code.period.max(1) as f32;
        let copied = self.copied.as_deref() == Some(entry.id.as_str());
        let words = match copied {
            true => TextRole::BodyEmphasis
                .apply(div())
                .text_color(p.success)
                .child(crate::i18n::t("Copied")),
            false => TextRole::TitleEmphasis
                .apply(div())
                .font_features(tabular_digits())
                .text_color(if hurry { p.destructive } else { p.text })
                .child(code.grouped()),
        };
        Some(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(space::M))
                .child(words)
                .child(progress_ring(
                    RING,
                    left,
                    p.progress_track,
                    if hurry {
                        p.destructive
                    } else {
                        p.text_secondary
                    },
                ))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, title: &str, name: &str, site: &str) -> Entry {
        Entry {
            id: id.to_owned(),
            title: title.to_owned(),
            issuer: title.to_owned(),
            name: name.to_owned(),
            sites: vec![site.to_owned()],
        }
    }

    fn some() -> Vec<Entry> {
        vec![
            entry("a", "GitHub", "ada", "github.com"),
            entry("b", "Vercel", "ada@example.com", "vercel.com"),
            entry("c", "GitHub", "work", "github.com"),
        ]
    }

    fn ids(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|entry| entry.id.as_str()).collect()
    }

    #[test]
    fn search_reads_names_accounts_and_sites_in_any_order() {
        assert_eq!(ids(&matching(&some(), "")), ["a", "b", "c"]);
        assert_eq!(ids(&matching(&some(), "ada GIT")), ["a"]);
        assert_eq!(ids(&matching(&some(), "vercel.com")), ["b"]);
        assert!(matching(&some(), "nothing").is_empty());
    }

    #[test]
    fn codes_for_this_site_come_first_in_the_order_they_were_offered() {
        let here = ["c".to_owned(), "a".to_owned(), "gone".to_owned()];
        let (first, rest) = arranged(some(), &here);
        assert_eq!(ids(&first), ["c", "a"]);
        assert_eq!(ids(&rest), ["b"]);
    }

    #[test]
    fn a_row_is_spoken_with_its_account() {
        assert_eq!(spoken_name(&some()[0]), "GitHub, ada");
        assert_eq!(spoken_name(&entry("d", "Mail", "Mail", "")), "Mail");
    }
}
