use std::sync::Arc;

use ardia_state::ProfileId;
use ardia_state::omnibox::open_later::clock_time;
use ardia_state::schedule::{PageToOpen, WallTime};
use futures::channel::oneshot;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    IntoElement, ParentElement, PromptResponse, Render, SharedString, Styled, Subscription, Window,
    div, prelude::*,
};

use super::{
    Place, day_label, days_offered, left_out, now, page_label, place_of, places, time_label,
};
use crate::alert::{BUTTON_HEIGHT, window_palette};
use crate::host::UiHost;
use crate::look::{Palette, ui_font};
use crate::primitives::a11y::{Accessible, Role};
use crate::primitives::controls::{ButtonKind, PopUp, PushButton, Select, text_field};
use crate::primitives::list::{Row, group};
use crate::primitives::sheets::{Dialog, dialog_title, sheet_message, sheet_note};
use crate::primitives::text_input::{InputEvent, InputStyle, TextInput};
use crate::primitives::tokens::{SheetSize, space};
use crate::scale::px;

const SAVED: usize = 0;
const CANCELED: usize = 1;
const TIME_WIDTH: f32 = 96.0;
const NO_TIME: &str = "Enter a time, like 6:00 AM.";
const PAST: &str = "That time has passed. Choose a later one.";

pub struct OpenLaterView {
    host: Arc<dyn UiHost>,
    page: PageToOpen,
    editing: bool,
    days: Vec<i64>,
    day: usize,
    places: Vec<Place>,
    place: usize,
    left_out: Option<String>,
    time: Entity<TextInput>,
    problem: Option<&'static str>,
    answer: Option<oneshot::Sender<Option<PageToOpen>>>,
    p: Palette,
    _events: Subscription,
}

impl OpenLaterView {
    fn new(
        host: Arc<dyn UiHost>,
        profile: &ProfileId,
        page: PageToOpen,
        editing: bool,
        p: Palette,
        answer: oneshot::Sender<Option<PageToOpen>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let status = host.sync_status();
        let mut places = places(&status, profile);
        let place = places
            .iter()
            .position(|place| place.to == page.to)
            .unwrap_or_else(|| {
                places.push(place_of(&page.to, &status, profile));
                places.len() - 1
            });
        let days = days_offered(page.opens, now());
        let day = days
            .iter()
            .position(|day| *day == page.opens.day())
            .unwrap_or(0);
        let time = cx.new(|cx| {
            let mut time = TextInput::new("6:00 AM", cx);
            time.set_style(InputStyle::palette(&p), cx);
            time.set_label(crate::i18n::text("Time"));
            time.set_text(time_label(page.opens.minute()), true, cx);
            time
        });
        let events = cx.subscribe(&time, |view, _, event: &InputEvent, cx| match event {
            InputEvent::Submit(_) => view.save(cx),
            InputEvent::Cancel => view.cancel(cx),
            InputEvent::Changed { .. } if view.problem.take().is_some() => cx.notify(),
            _ => {}
        });
        OpenLaterView {
            left_out: left_out(&status, profile),
            host,
            page,
            editing,
            days,
            day,
            places,
            place,
            time,
            problem: None,
            answer: Some(answer),
            p,
            _events: events,
        }
    }

    pub fn time(&self) -> &Entity<TextInput> {
        &self.time
    }

    pub fn choose_day(&mut self, index: usize, cx: &mut Context<Self>) {
        self.day = index;
        self.problem = None;
        cx.notify();
    }

    pub fn choose_place(&mut self, index: usize, cx: &mut Context<Self>) {
        self.place = index;
        cx.notify();
    }

    fn chosen(&self, cx: &App) -> Result<WallTime, &'static str> {
        let minute = clock_time(self.time.read(cx).text()).ok_or(NO_TIME)?;
        let day = self.days.get(self.day).ok_or(NO_TIME)?;
        let opens = WallTime::on(*day, minute);
        if opens.since(now()) > 0 {
            Ok(opens)
        } else {
            Err(PAST)
        }
    }

    pub fn save(&mut self, cx: &mut Context<Self>) {
        match self.chosen(cx) {
            Ok(opens) => {
                let to = self
                    .places
                    .get(self.place)
                    .and_then(|place| place.to.clone());
                let page = PageToOpen {
                    opens,
                    to,
                    ..self.page.clone()
                };
                self.answer_with(Some(page), SAVED, cx);
            }
            Err(problem) => {
                self.problem = Some(problem);
                cx.notify();
            }
        }
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.answer_with(None, CANCELED, cx);
    }

    fn answer_with(&mut self, page: Option<PageToOpen>, choice: usize, cx: &mut Context<Self>) {
        if let Some(answer) = self.answer.take() {
            let _ = answer.send(page);
        }
        cx.emit(PromptResponse(choice));
    }

    fn choice(
        &self,
        id: &'static str,
        title: &'static str,
        choices: Vec<SharedString>,
        selected: usize,
        pick: impl Fn(&mut Self, usize, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shown = choices.get(selected).cloned().unwrap_or_default();
        let trigger = PopUp::raw(id, shown, &self.p).label(crate::i18n::t(title));
        let view = cx.entity();
        let select = Select::new(
            trigger,
            choices.into_iter().map(|choice| (choice, None)).collect(),
            selected,
            move |index, _, cx| view.update(cx, |view, cx| pick(view, index, cx)),
        )
        .native_menu(self.host.clone());
        Row::new(SharedString::from(format!("{id}-row")), &self.p)
            .title(title)
            .child(div().debug_selector(move || id.into()).child(select))
            .into_any_element()
    }

    fn rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let today = now();
        let days = self.days.iter().map(|day| day_label(*day, today).into());
        let places = self.places.iter().map(|place| place.label.clone().into());
        let (days, places) = (days.collect(), places.collect());
        let time = div()
            .debug_selector(|| "open-later-time".into())
            .w(px(TIME_WIDTH))
            .child(text_field(&self.time, &self.p, self.problem.is_some()));
        vec![
            self.choice(
                "open-later-day",
                "Day",
                days,
                self.day,
                Self::choose_day,
                cx,
            ),
            Row::new("open-later-time-row", &self.p)
                .title("Time")
                .child(time)
                .into_any_element(),
            self.choice(
                "open-later-place",
                "Open on",
                places,
                self.place,
                Self::choose_place,
                cx,
            ),
        ]
    }

    fn note(&self) -> SharedString {
        let is_everywhere = self
            .places
            .get(self.place)
            .is_some_and(|place| place.to.is_none());
        let names = self.left_out.as_ref().filter(|_| is_everywhere);
        match names {
            Some(names) => crate::i18n::tf(
                "Each device uses its own clock. Not available yet on {names}.",
                &[("names", names)],
            )
            .into(),
            None => crate::i18n::text(
                "Each device uses its own clock. If it’s asleep or Gaz is closed then, the page opens when you’re back, up to 24 hours later.",
            ),
        }
    }
}

impl EventEmitter<PromptResponse> for OpenLaterView {}

impl Focusable for OpenLaterView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.time.read(cx).focus_handle(cx)
    }
}

impl Render for OpenLaterView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let (width, _) = crate::scale::logical_size(window.viewport_size());
        let available = width * 0.9;
        let narrow = available < SheetSize::S.width();
        let cancel = window.handler_for(&cx.entity(), |view: &mut Self, _, cx| view.cancel(cx));
        let submit = window.handler_for(&cx.entity(), |view: &mut Self, _, cx| view.save(cx));
        let (title, confirm) = if self.editing {
            ("Edit Scheduled Page", "Save")
        } else {
            ("Open Later", "Schedule")
        };
        let title = crate::i18n::text(title);
        let page = SharedString::from(page_label(&self.page.url, &self.page.title));
        let button = |id: &'static str, label: &'static str, kind: ButtonKind| {
            div()
                .debug_selector(move || id.into())
                .when(!narrow, |button| button.flex_1())
                .flex()
                .flex_col()
                .child(
                    PushButton::new(id, label, &p)
                        .kind(kind)
                        .height(BUTTON_HEIGHT)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if kind == ButtonKind::Primary {
                                view.save(cx);
                            } else {
                                view.cancel(cx);
                            }
                        })),
                )
        };
        let buttons = [
            button("open-later-cancel", "Cancel", ButtonKind::Plain),
            button("open-later-save", confirm, ButtonKind::Primary),
        ];
        let message = match self.problem {
            Some(problem) => sheet_message(
                p.destructive,
                "open-later-problem",
                crate::i18n::text(problem),
            )
            .into_any_element(),
            None => sheet_note(p.text_secondary)
                .child(self.note())
                .into_any_element(),
        };
        let dialog = Dialog::sheet(("open-later", cx.entity_id()), SheetSize::S, &p)
            .max_width(available)
            .when(narrow, |dialog| dialog.pad(space::L))
            .on_dismiss(cancel)
            .on_submit(submit)
            .child(dialog_title(title.clone(), Some(page), None, &p))
            .child(div().mt(px(space::L)).child(group(&p, self.rows(cx))))
            .child(message)
            .child(
                div()
                    .mt(px(space::XL))
                    .flex()
                    .flex_none()
                    .when(narrow, |row| row.flex_col())
                    .gap(px(space::M))
                    .children(buttons),
            );
        div()
            .id("open-later")
            .occlude()
            .a11y(Role::AlertDialog, title)
            .size_full()
            .font_family(ui_font())
            .child(dialog)
    }
}

pub fn ask(
    host: Arc<dyn UiHost>,
    profile: &ProfileId,
    page: PageToOpen,
    editing: bool,
    window: &mut Window,
    cx: &mut App,
) -> oneshot::Receiver<Option<PageToOpen>> {
    let (answer, reply) = oneshot::channel();
    let profile = profile.clone();
    window.defer(cx, move |window, cx| {
        let p = window_palette(window, cx);
        let view = cx.new(|cx| OpenLaterView::new(host, &profile, page, editing, p, answer, cx));
        drop(window.prompt_with_view(view, cx));
    });
    reply
}
