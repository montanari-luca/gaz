use ardia_state::TabId;
use ardia_state::windows::ToastKind;
use ardia_theme::layout::panel;
use ardia_theme::tokens::{icon_button, radius, space};
use gpui::{
    AnimationExt, AnyElement, App, ClickEvent, Context, IntoElement, ParentElement, SharedString,
    Styled, Task, Window, div, prelude::*,
};

use crate::authenticator::face::{account_face, account_lines, icon_slot, two_lines};
use crate::authenticator::offer::{CodeOffer, OfferedAccount, OfferedCodes, offer_place};
use crate::authenticator::{
    self, AuthenticatorAnswer, AuthenticatorCall, AuthenticatorProblem, AuthenticatorReply,
    problem_text,
};
use crate::i18n::{t, tf};
use crate::msg::Msg;
use crate::primitives::controls::IconButton;
use crate::primitives::icons::{Icon, icon};
use crate::primitives::list::{ListRow, ListRowDensity};
use crate::primitives::tokens::typography::TextRole;
use crate::scale::px;
use crate::sidebar::motion_clock;
use crate::site::{SiteMsg, SiteUi};
use crate::window::browser_window::BrowserWindowView;
use crate::window::chrome::Chrome;
use crate::window::layout::Rect;

const WIDTH: f32 = 300.;
const ROW_HEIGHT: f32 = 44.;
const NOTE_HEIGHT: f32 = 24.;
const RISE: f32 = 3.;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CodeOfferMsg {
    Fill { tab: TabId, id: String },
    Unlock(TabId),
    More,
    PutAside(TabId),
}

fn say(msg: CodeOfferMsg) -> Msg {
    Msg::Site(SiteMsg::CodeOffer(msg))
}

fn sending(c: &Chrome, msg: Msg) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
    let emit = c.emit.clone();
    move |_, window, cx| emit.send(msg.clone(), window, cx)
}

fn height_of(offer: &CodeOffer) -> f32 {
    let rows = offer.shown().len().max(1) as f32 * ROW_HEIGHT;
    let more = if offer.has_more() {
        panel::ROW_HEIGHT
    } else {
        0.
    };
    let note = if offer.is_first_time() {
        NOTE_HEIGHT
    } else {
        0.
    };
    rows + more + note + panel::ROW_INSET * 2.
}

struct Offered<'a, 'b> {
    c: &'a Chrome<'b>,
    tab: &'a TabId,
    key: String,
}

impl Offered<'_, '_> {
    fn guarded(&self, msg: CodeOfferMsg) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
        sending(
            self.c,
            Msg::Site(SiteMsg::Guarded {
                key: self.key.clone(),
                then: vec![say(msg)],
            }),
        )
    }

    fn row(&self, id: String, label: String, msg: CodeOfferMsg, height: f32) -> ListRow {
        ListRow::new(gpui::ElementId::Name(id.into()), self.c.p)
            .density(ListRowDensity::Panel)
            .height(height)
            .label(label)
            .on_click(self.guarded(msg))
    }

    fn account(&self, account: &OfferedAccount) -> AnyElement {
        let entry = &account.entry;
        let key = format!("code-offer:{}", entry.id);
        let selector = key.clone();
        let msg = CodeOfferMsg::Fill {
            tab: self.tab.clone(),
            id: entry.id.clone(),
        };
        let label = tf(
            "Fill the code for {account}",
            &[("account", &entry.spoken())],
        );
        let profile = self.c.state.tab_profile(self.tab);
        let row = self
            .row(key, label, msg, ROW_HEIGHT)
            .child(account_face(
                self.c.host.as_ref(),
                Some(&profile),
                entry,
                self.c.p,
            ))
            .child(account_lines(entry, self.c.p));
        div()
            .debug_selector(move || selector)
            .child(row)
            .into_any_element()
    }

    fn locked(&self) -> AnyElement {
        let p = self.c.p;
        let view = self.c.host.authenticator();
        let with = view
            .and_then(|view| view.device_opens())
            .unwrap_or("Authenticator password");
        let row = self
            .row(
                "code-offer-unlock".to_owned(),
                t("Unlock to fill your code").to_owned(),
                CodeOfferMsg::Unlock(self.tab.clone()),
                ROW_HEIGHT,
            )
            .child(icon_slot(icon(Icon::Lock, panel::ICON_SIZE, p.icon)))
            .child(two_lines(
                t("Unlock to fill your code").into(),
                Some(t(with).into()),
                p,
            ));
        div()
            .debug_selector(|| "code-offer-unlock".into())
            .child(row)
            .into_any_element()
    }

    fn more(&self) -> AnyElement {
        let row = self
            .row(
                "code-offer-more".to_owned(),
                t("More Codes…").to_owned(),
                CodeOfferMsg::More,
                panel::ROW_HEIGHT,
            )
            .child(icon_slot(div()))
            .child(
                TextRole::Body
                    .apply(div())
                    .text_color(self.c.p.text_secondary)
                    .child(t("More Codes…")),
            );
        div()
            .debug_selector(|| "code-offer-more".into())
            .child(row)
            .into_any_element()
    }

    fn note(&self, offer: &CodeOffer) -> AnyElement {
        let words = match offer.remembers {
            true => tf(
                "First time on {site}. Gaz remembers your choice.",
                &[("site", &offer.site)],
            ),
            false => tf("First time on {site}.", &[("site", &offer.site)]),
        };
        TextRole::Caption
            .apply(div())
            .debug_selector(|| "code-offer-note".into())
            .h(px(NOTE_HEIGHT))
            .px(px(panel::ROW_PADDING))
            .truncate()
            .text_color(self.c.p.text_secondary)
            .child(words)
            .into_any_element()
    }

    fn close(&self) -> AnyElement {
        div()
            .flex_none()
            .h(px(ROW_HEIGHT))
            .flex()
            .items_center()
            .child(
                IconButton::new("code-offer-close", Icon::XMark, self.c.p)
                    .selector("code-offer-close")
                    .size(icon_button::S)
                    .tooltip(t("Not on This Page"), self.c.p)
                    .on_click(sending(
                        self.c,
                        say(CodeOfferMsg::PutAside(self.tab.clone())),
                    )),
            )
            .into_any_element()
    }
}

impl SiteUi {
    fn note_code_offer(&self, tab: &TabId, key: &str, place: (f32, f32)) {
        let before = self.code_places.borrow_mut().insert(tab.clone(), place);
        if before != Some(place) {
            self.seen.borrow_mut().remove(key);
        }
        self.note_visible(key);
    }
}

pub fn code_offer(
    c: &Chrome,
    ui: &SiteUi,
    tab: &TabId,
    zoom: f64,
    page: Rect,
) -> Option<AnyElement> {
    let drawn = drawn_offer(c, ui, tab, zoom, page);
    if drawn.is_none() {
        ui.code_places.borrow_mut().remove(tab);
    }
    drawn
}

fn drawn_offer(c: &Chrome, ui: &SiteUi, tab: &TabId, zoom: f64, page: Rect) -> Option<AnyElement> {
    if ui.code_work.as_ref().is_some_and(|work| work.tab == *tab) {
        return None;
    }
    let offer = c.host.code_offer(tab)?;
    let height = height_of(&offer);
    let (x, y) = offer_place(
        offer.rect,
        zoom as f32,
        (page.w, page.h),
        (WIDTH, height),
        space::S,
    )?;
    let locked = offer.codes == OfferedCodes::Locked;
    let key = format!("code-offer:{tab}:{}:{locked}", offer.site);
    ui.note_code_offer(tab, &key, (x, y));
    let offered = Offered {
        c,
        tab,
        key: key.clone(),
    };
    let rows = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .when(locked, |this| this.child(offered.locked()))
        .children(offer.shown().iter().map(|account| offered.account(account)))
        .when(offer.has_more(), |this| this.child(offered.more()))
        .when(offer.is_first_time(), |this| {
            this.child(offered.note(&offer))
        });
    let body =
        c.p.command_panel("code-offer", radius::card())
            .debug_selector(|| "code-offer".into())
            .w(px(WIDTH))
            .h(px(height))
            .p(px(panel::ROW_INSET))
            .flex()
            .items_start()
            .gap(px(space::XS))
            .child(rows)
            .child(offered.close());
    let enter = gpui::Animation::new(crate::primitives::tokens::duration::base())
        .with_easing(|t| crate::primitives::tokens::Curve::Enter.ease(t));
    Some(
        div()
            .absolute()
            .left(px(page.x + x))
            .top(px(page.y + y))
            .child(div().child(body).with_animation(
                gpui::ElementId::Name(SharedString::from(key)),
                enter,
                |el, t| el.opacity(t).mt(px(-RISE * (1.0 - t))),
            ))
            .into_any_element(),
    )
}

pub struct CodeWork {
    tab: TabId,
    _task: Task<()>,
}

impl BrowserWindowView {
    pub(crate) fn code_offer_msg(
        &mut self,
        msg: CodeOfferMsg,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match msg {
            CodeOfferMsg::PutAside(tab) => self.host.put_code_offer_aside(&tab),
            CodeOfferMsg::More => self.open_authenticator(window, cx),
            CodeOfferMsg::Fill { tab, id } => self.fill_code(tab, id, window, cx),
            CodeOfferMsg::Unlock(tab) => {
                let view = self.host.authenticator();
                if view.and_then(|view| view.device_opens()).is_none() {
                    self.open_authenticator(window, cx);
                    return;
                }
                let reply = self
                    .host
                    .authenticator_call(AuthenticatorCall::UnlockWithDevice);
                self.do_code_work(tab, reply, window, cx, |view, tab, window, cx| {
                    let offer = view.host.code_offer(&tab);
                    if let Some(id) = offer.as_ref().and_then(CodeOffer::only_sure) {
                        view.fill_code(tab, id.to_owned(), window, cx);
                    }
                });
            }
        }
    }

    fn open_authenticator(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.handle(authenticator::panel::toggle(), window, cx);
    }

    fn fill_code(&mut self, tab: TabId, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let call = AuthenticatorCall::Fill {
            tab: tab.clone(),
            id,
        };
        let reply = self.host.authenticator_call(call);
        self.do_code_work(tab, reply, window, cx, |view, tab, window, cx| {
            if view.active_tab().is_some_and(|active| active.id == tab) {
                view.refocus_page(window, cx);
            }
        });
    }

    fn do_code_work(
        &mut self,
        tab: TabId,
        reply: AuthenticatorReply,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, TabId, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let working = tab.clone();
        let task = cx.spawn_in(window, async move |view, cx| {
            let outcome = reply.await.unwrap_or(Err(AuthenticatorProblem::Stopped));
            let _ = view.update_in(cx, |view, window, cx| {
                view.site.code_work = None;
                view.finish_code_work(tab, outcome, window, cx, then);
                cx.notify();
            });
        });
        self.site.code_work = Some(CodeWork {
            tab: working,
            _task: task,
        });
        cx.notify();
    }

    fn finish_code_work(
        &mut self,
        tab: TabId,
        outcome: Result<AuthenticatorAnswer, AuthenticatorProblem>,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, TabId, &mut Window, &mut Context<Self>),
    ) {
        let problem = match outcome {
            Ok(_) => return then(self, tab, window, cx),
            Err(AuthenticatorProblem::Cancelled) => return,
            Err(problem) => problem,
        };
        if matches!(
            problem,
            AuthenticatorProblem::Locked
                | AuthenticatorProblem::DeviceRefused(_)
                | AuthenticatorProblem::DeviceNotNow(_)
                | AuthenticatorProblem::DeviceChanged(_)
        ) {
            return self.open_authenticator(window, cx);
        }
        let now = motion_clock::now_ms();
        let toast =
            crate::popovers::toast::toast(problem_text(&problem), ToastKind::Info, None, now);
        self.push_toast(toast, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_suggestion_the_page_moves_or_hides_ignores_clicks_until_it_settles_again() {
        let mut ui = SiteUi::guarded(true);
        let tab = TabId::new("a");
        let after = |ui: &SiteUi, ms| ui.seen.borrow()["key"] + Duration::from_millis(ms);
        ui.note_code_offer(&tab, "key", (10.0, 20.0));
        let settled = after(&ui, 1_000);
        assert!(ui.input_allowed("key", settled));
        ui.last_input = None;
        ui.note_code_offer(&tab, "key", (10.0, 20.0));
        assert!(ui.input_allowed("key", settled));
        ui.last_input = None;

        ui.note_code_offer(&tab, "key", (90.0, 20.0));
        let moved = after(&ui, 100);
        assert!(!ui.input_allowed("key", moved));
        ui.last_input = None;
        let settled = after(&ui, 1_000);
        assert!(ui.input_allowed("key", settled));
        ui.last_input = None;

        ui.code_places.borrow_mut().remove(&tab);
        ui.note_code_offer(&tab, "key", (90.0, 20.0));
        let back = after(&ui, 100);
        assert!(!ui.input_allowed("key", back));
    }
}
