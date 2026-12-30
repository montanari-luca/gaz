use gpui::{
    AnyElement, App, Context, Entity, IntoElement, ParentElement, Styled, Window, div,
    prelude::FluentBuilder,
};

use super::{Asking, AuthenticatorPanel, Page, parts};
use crate::authenticator::{AuthenticatorAnswer, AuthenticatorCall, NewAccount, Preview, Secret};
use crate::look::Palette;
use crate::primitives::controls::{
    ButtonKind, Checkbox, IconButton, PushButton, separator, text_field,
};
use crate::primitives::icons::Icon;
use crate::primitives::text_input::TextInput;
use crate::primitives::tokens::space;
use crate::primitives::tokens::typography::TextRole;
use crate::scale::px;
use ardia_state::omnibox::url::display_host;
use ardia_theme::tokens::icon_button;

const NAMES_SHOWN: usize = 4;

fn typed(input: &Entity<TextInput>, cx: &App) -> String {
    input.read(cx).text().trim().to_owned()
}

impl AuthenticatorPanel {
    fn site_shown(&self) -> Option<String> {
        let state = self.host.store().snapshot();
        let tab = state.tab(self.tab.as_ref()?.as_str())?;
        crate::site::model::site_origin(&tab.url)?
            .strip_prefix("https://")
            .map(str::to_owned)
    }

    pub(super) fn add_by_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = Secret::new(typed(&self.key, cx));
        if key.expose().is_empty() {
            return;
        }
        let site = self.site_shown().filter(|_| self.for_this_site);
        let account = NewAccount {
            issuer: typed(&self.issuer, cx),
            name: typed(&self.name, cx),
            key,
            site: site.unwrap_or_default(),
        };
        let call = AuthenticatorCall::Add(account);
        self.ask(Asking::Add, call, window, cx, Self::added);
    }

    fn added(&mut self, answer: AuthenticatorAnswer, window: &mut Window, cx: &mut Context<Self>) {
        self.back_to_codes(window, cx);
        let AuthenticatorAnswer::Added { ids, .. } = answer else {
            return;
        };
        self.just_added = ids;
    }

    fn read_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tab.clone() else {
            return;
        };
        let call = AuthenticatorCall::ReadPage(tab);
        self.ask(Asking::Page, call, window, cx, |view, answer, _, _| {
            if let AuthenticatorAnswer::Preview(found) = answer {
                view.page = Page::Found(found);
            }
        });
    }

    fn take_found(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Page::Found(found) = &self.page else {
            return;
        };
        let call = AuthenticatorCall::Import {
            chosen: found.fresh(),
            trash_file: false,
        };
        self.ask(Asking::Add, call, window, cx, Self::added);
    }

    fn back(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        IconButton::new("authenticator-back", Icon::ChevronLeft, p)
            .selector("authenticator-back")
            .size(icon_button::L)
            .tooltip(crate::i18n::t("Back"), p)
            .on_click(cx.listener(|view, _, window, cx| view.back_to_codes(window, cx)))
            .into_any_element()
    }

    fn for_site(&self, p: &Palette, cx: &mut Context<Self>) -> Option<Checkbox> {
        let site = display_host(&self.site_shown()?);
        let panel = cx.entity().downgrade();
        Some(
            Checkbox::raw(
                "authenticator-for-site",
                self.for_this_site,
                crate::i18n::tf("Use it on {site}", &[("site", &site)]),
                p,
            )
            .on_toggle(move |on, _, cx| {
                let _ = panel.update(cx, |view, cx| {
                    view.for_this_site = on;
                    cx.notify();
                });
            }),
        )
    }

    pub(super) fn adding(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let ready = !typed(&self.key, cx).is_empty();
        let scan = PushButton::new("authenticator-read-page", "Scan This Page", p)
            .selector("authenticator-read-page")
            .loading(self.asking == Some(Asking::Page))
            .disabled(self.tab.is_none())
            .on_click(cx.listener(|view, _, window, cx| view.read_page(window, cx)));
        let add = PushButton::new("authenticator-add-key", "Add", p)
            .selector("authenticator-add-key")
            .kind(ButtonKind::Primary)
            .loading(self.asking == Some(Asking::Add))
            .disabled(!ready)
            .on_click(cx.listener(|view, _, window, cx| view.add_by_key(window, cx)));
        div()
            .child(parts::header(
                "Add Account",
                Some(self.back(p, cx)),
                Vec::new(),
                p,
            ))
            .child(
                parts::padded()
                    .child(parts::text(
                        "Is the site showing a QR code? Gaz can read it from this page.",
                        p,
                    ))
                    .child(div().flex().child(scan))
                    .child(separator(p))
                    .child(parts::text("Or type the setup key the site gives you.", p))
                    .child(text_field(&self.issuer, p, false))
                    .child(text_field(&self.name, p, false))
                    .child(text_field(&self.key, p, false))
                    .children(self.for_site(p, cx))
                    .children(parts::problem(self.problem.as_ref(), p))
                    .child(div().flex().justify_end().child(add)),
            )
            .into_any_element()
    }

    pub(super) fn found(&self, found: &Preview, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let names = found.found.iter().take(NAMES_SHOWN).map(|one| {
            let detail = match one.already {
                true => crate::i18n::t("Already in Gaz").to_owned(),
                false => one.name.clone(),
            };
            div()
                .flex()
                .items_baseline()
                .gap(px(space::S))
                .child(
                    TextRole::BodyEmphasis
                        .apply(div())
                        .text_color(p.text)
                        .child(one.title.clone()),
                )
                .child(
                    TextRole::Supporting
                        .apply(div())
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(p.text_secondary)
                        .child(detail),
                )
        });
        let more = found.found.len().saturating_sub(NAMES_SHOWN);
        let add = PushButton::new("authenticator-add-found", "Add", p)
            .selector("authenticator-add-found")
            .kind(ButtonKind::Primary)
            .loading(self.asking == Some(Asking::Add))
            .disabled(found.fresh().is_empty())
            .on_click(cx.listener(|view, _, window, cx| view.take_found(window, cx)));
        div()
            .child(parts::header(
                "Found on This Page",
                Some(self.back(p, cx)),
                Vec::new(),
                p,
            ))
            .child(
                parts::padded()
                    .children(names)
                    .when(more > 0, |this| {
                        this.child(parts::text(
                            crate::i18n::tf("And {count} more", &[("count", &more.to_string())]),
                            p,
                        ))
                    })
                    .children(parts::problem(self.problem.as_ref(), p))
                    .child(div().flex().justify_end().child(add)),
            )
            .into_any_element()
    }
}
