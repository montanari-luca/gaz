use std::collections::HashMap;
use std::sync::Arc;

use ardia_state::{Action, ProfilePatch};
use ardia_theme::new_tab_background::{ALL, Background, Category, Raster, THUMBNAIL_SECONDS};
use ardia_theme::{ProfileTheme, RgbaColor};
use gpui::{
    AnyElement, App, Entity, IntoElement, ParentElement, RenderImage, SharedString, Styled,
    StyledImage, Window, div, img, linear_color_stop, linear_gradient, prelude::*,
};

use super::layout::Arrangement;
use super::{PersonalizeCorner, PersonalizeUi, write_theme};
use crate::msg::Msg;
use crate::primitives::a11y::{Accessible, Role};
use crate::primitives::controls::{ButtonKind, PushButton, Segmented, tooltip};
use crate::primitives::theme_bridge::hsla;
use crate::primitives::tokens::space;
use crate::primitives::tokens::typography::TextRole;
use crate::scale::px;
use ardia_theme::tokens::radius;

const TITLE: &str = "Background";
const PLAIN: &str = "None";
const CATEGORIES: [Category; 2] = [Category::Animated, Category::Still];
const TILE_SHAPE: f32 = 0.62;
const THUMBNAIL: (usize, usize) = (200, 124);
const SWATCH: (f32, f32) = (52., 32.);
const GRADIENT_ANGLE: f32 = 90.;

#[derive(Clone, Default)]
pub(super) struct Shelf {
    category: Option<Category>,
    offered: Option<&'static str>,
    replaced: Option<Replaced>,
}

#[derive(Clone)]
struct Replaced {
    before: Option<ProfileTheme>,
    after: ProfileTheme,
    background: &'static Background,
}

enum Suggestion {
    Match(&'static Background, ProfileTheme),
    Undo(Replaced),
}

impl Shelf {
    pub(super) fn closed(&mut self) {
        *self = Shelf::default();
    }

    fn suggestion(&self, corner: &PersonalizeCorner) -> Option<Suggestion> {
        let offer = corner
            .background
            .filter(|shown| self.offered == Some(shown.id))
            .and_then(|shown| {
                let theme = shown.suggested_theme(&current(corner))?;
                Some(Suggestion::Match(shown, theme))
            });
        offer.or_else(|| {
            self.replaced
                .clone()
                .filter(|replaced| corner.stored.as_ref() == Some(&replaced.after))
                .map(Suggestion::Undo)
        })
    }
}

fn current(corner: &PersonalizeCorner) -> ProfileTheme {
    corner
        .stored
        .clone()
        .unwrap_or_else(|| crate::theme_editor::preset_starting_theme(corner.swatch))
}

fn thumbnail(background: &'static Background) -> Arc<RenderImage> {
    thread_local! {
        static DRAWN: std::cell::RefCell<HashMap<&'static str, Arc<RenderImage>>> =
            std::cell::RefCell::default();
    }
    DRAWN.with_borrow_mut(|drawn| {
        Arc::clone(drawn.entry(background.id).or_insert_with(|| {
            let (width, height) = THUMBNAIL;
            let pixels = background.render(Raster::square(width, height), THUMBNAIL_SECONDS);
            let pixels =
                image::RgbaImage::from_raw(width as u32, height as u32, pixels).unwrap_or_default();
            Arc::new(RenderImage::new([image::Frame::new(pixels)]))
        }))
    })
}

fn tile(
    corner: &PersonalizeCorner,
    ui: &Entity<PersonalizeUi>,
    background: Option<&'static Background>,
    width: f32,
) -> AnyElement {
    let p = &corner.p;
    let key = background.map_or("none", |shown| shown.id);
    let name = background.map_or(PLAIN, |shown| shown.name);
    let selected = corner.background.map(|shown| shown.id) == background.map(|shown| shown.id);
    let id = SharedString::from(format!("personalize-background:{key}"));
    let selector = id.clone();
    let group = SharedString::from(format!("background-tile:{key}"));
    let emit = corner.emit.clone();
    let profile = corner.profile.clone();
    let ui = ui.clone();
    let face = div()
        .id("picture")
        .w(px(width))
        .h(px((width * TILE_SHAPE).round()))
        .flex()
        .items_center()
        .justify_center()
        .map(|face| PushButton::picture_frame(face, group.clone(), selected, p))
        .map(|face| match background {
            Some(shown) => face.child(
                img(thumbnail(shown))
                    .size_full()
                    .rounded(px(radius::card()))
                    .object_fit(gpui::ObjectFit::Cover),
            ),
            None => face.child(
                TextRole::Supporting
                    .apply(div())
                    .text_color(p.text_secondary)
                    .child(crate::i18n::t(PLAIN)),
            ),
        });
    PushButton::choice(id, name, selected)
        .debug_selector(move || selector.to_string())
        .group(group)
        .flex_none()
        .on_click(move |_, window, cx| {
            let Some(profile) = profile.clone() else {
                return;
            };
            ui.update(cx, |ui, cx| {
                ui.shelf.offered = background.map(|shown| shown.id);
                cx.notify();
            });
            if selected {
                return;
            }
            emit.send(
                Msg::Store(Action::UpdateProfile {
                    profile,
                    patch: ProfilePatch {
                        new_tab_background: Some(background.map(|shown| shown.id.to_owned())),
                        ..ProfilePatch::default()
                    },
                }),
                window,
                cx,
            );
        })
        .when(background.is_some(), |this| {
            this.tooltip(tooltip(name.into(), p))
        })
        .child(face)
        .into_any_element()
}

fn gradient(colors: [RgbaColor; 3]) -> AnyElement {
    let [from, middle, to] = colors.map(hsla);
    let half = |left, right| {
        div().flex_1().h_full().bg(linear_gradient(
            GRADIENT_ANGLE,
            linear_color_stop(left, 0.),
            linear_color_stop(right, 1.),
        ))
    };
    div()
        .flex_none()
        .w(px(SWATCH.0))
        .h(px(SWATCH.1))
        .rounded(px(radius::control()))
        .overflow_hidden()
        .flex()
        .child(half(from, middle))
        .child(half(middle, to))
        .into_any_element()
}

fn suggestion_card(
    corner: &PersonalizeCorner,
    ui: &Entity<PersonalizeUi>,
    suggestion: Suggestion,
) -> AnyElement {
    let p = &corner.p;
    let (background, text) = match &suggestion {
        Suggestion::Match(shown, _) => (*shown, "Match your theme to {background}?"),
        Suggestion::Undo(replaced) => (replaced.background, "Your theme matches {background}."),
    };
    let text = crate::i18n::tf(text, &[("background", crate::i18n::t(background.name))]);
    let write = {
        let emit = corner.emit.clone();
        let profile = corner.profile.clone();
        move |theme: Option<ProfileTheme>, window: &mut Window, cx: &mut App| {
            write_theme(&emit, &profile, theme, window, cx);
        }
    };
    let buttons = match suggestion {
        Suggestion::Match(shown, after) => {
            let (keep, take) = (ui.clone(), ui.clone());
            let stored = corner.stored.clone();
            vec![
                PushButton::new("personalize-keep-theme", "Keep mine", p)
                    .selector("personalize-keep-theme")
                    .on_click(move |_, _, cx| {
                        keep.update(cx, |ui, cx| {
                            ui.shelf.offered = None;
                            cx.notify();
                        });
                    }),
                PushButton::new("personalize-match-theme", "Match theme", p)
                    .selector("personalize-match-theme")
                    .kind(ButtonKind::Primary)
                    .on_click(move |_, window, cx| {
                        take.update(cx, |ui, cx| {
                            let before = match ui.shelf.replaced.take() {
                                Some(last) if stored.as_ref() == Some(&last.after) => last.before,
                                _ => stored.clone(),
                            };
                            ui.shelf.offered = None;
                            ui.shelf.replaced = Some(Replaced {
                                before,
                                after: after.clone(),
                                background: shown,
                            });
                            cx.notify();
                        });
                        write(Some(after.clone()), window, cx);
                    }),
            ]
        }
        Suggestion::Undo(replaced) => {
            let undo = ui.clone();
            vec![
                PushButton::new("personalize-undo-theme", "Undo", p)
                    .selector("personalize-undo-theme")
                    .on_click(move |_, window, cx| {
                        undo.update(cx, |ui, cx| {
                            ui.shelf.replaced = None;
                            ui.shelf.offered = None;
                            cx.notify();
                        });
                        write(replaced.before.clone(), window, cx);
                    }),
            ]
        }
    };
    let wide = corner.arrangement.side_by_side();
    let row = div()
        .p(px(space::ML))
        .flex()
        .gap(px(space::ML))
        .map(|this| {
            if wide {
                this.items_center()
            } else {
                this.flex_col()
            }
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(space::ML))
                .child(gradient(background.theme))
                .child(
                    TextRole::Supporting
                        .apply(div())
                        .flex_1()
                        .min_w_0()
                        .text_color(p.text)
                        .child(text),
                ),
        )
        .child(
            div()
                .flex_none()
                .flex()
                .justify_end()
                .gap(px(space::M))
                .children(buttons),
        );
    PushButton::card_face(div(), false, p)
        .id("personalize-suggestion")
        .debug_selector(|| "personalize-suggestion".into())
        .child(row)
        .into_any_element()
}

pub(super) fn section(
    corner: &PersonalizeCorner,
    shelf: &Shelf,
    ui: &Entity<PersonalizeUi>,
) -> AnyElement {
    let p = &corner.p;
    let category = shelf
        .category
        .or(corner.background.map(|shown| shown.category))
        .unwrap_or(Category::Animated);
    let columns = match corner.arrangement {
        Arrangement::SideBySide => 5,
        Arrangement::Stacked => 3,
    };
    let gaps = space::M * (columns - 1) as f32;
    let width = ((corner.arrangement.content_width() - gaps) / columns as f32).floor();
    let choices: Vec<Option<&'static Background>> = std::iter::once(None)
        .chain(
            ALL.iter()
                .filter(|shown| shown.category == category)
                .map(Some),
        )
        .collect();
    let switch = ui.clone();
    div()
        .flex()
        .flex_col()
        .gap(px(space::ML))
        .children(
            shelf
                .suggestion(corner)
                .map(|suggestion| suggestion_card(corner, ui, suggestion)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    TextRole::SupportingEmphasis
                        .apply(div())
                        .text_color(p.text)
                        .child(crate::i18n::t(TITLE)),
                )
                .child(
                    Segmented::new(
                        "personalize-background-kind",
                        usize::from(category == Category::Still),
                        p,
                    )
                    .label(TITLE)
                    .selector("personalize-background-kind")
                    .option("Animated", None)
                    .option("Static", None)
                    .on_select(move |index, _, cx| {
                        switch.update(cx, |ui, cx| {
                            ui.shelf.category = CATEGORIES.get(index).copied();
                            cx.notify();
                        });
                    }),
                ),
        )
        .child(
            div()
                .id("personalize-backgrounds")
                .a11y(Role::RadioGroup, TITLE)
                .flex()
                .flex_col()
                .gap(px(space::M))
                .children(choices.chunks(columns).map(|row| {
                    div()
                        .flex()
                        .gap(px(space::M))
                        .children(row.iter().map(|shown| tile(corner, ui, *shown, width)))
                })),
        )
        .into_any_element()
}
