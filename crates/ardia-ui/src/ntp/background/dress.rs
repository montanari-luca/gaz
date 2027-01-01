use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use ardia_theme::RgbaColor;
use ardia_theme::new_tab_background::{Cover, Reach, Tone, VEIL, Veil};
use gpui::{
    AnyElement, Corners, IntoElement, ParentElement, Styled, Window, WindowId, canvas, div, fill,
};

use super::sheet::Sheet;
use crate::look::Look;
use crate::primitives::theme_bridge::{hsla, theme_color};

type Frosts = HashMap<(WindowId, Tone), Vec<Weak<Sheet>>>;

thread_local! {
    static FROSTS: RefCell<Frosts> = RefCell::new(HashMap::new());
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Tint {
    tone: Tone,
    color: RgbaColor,
}

impl Tint {
    fn of(look: &Look) -> Tint {
        Tint {
            tone: Tone::of(look.dark),
            color: theme_color(look.p.ntp_bar).opaque(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Dress {
    bar: Tint,
    sidebar: Option<Tint>,
    shade: Option<(Tone, Reach)>,
}

impl Dress {
    pub(super) fn page(look: &Look) -> Dress {
        Dress {
            bar: Tint::of(look),
            sidebar: None,
            shade: None,
        }
    }

    pub(super) fn window(look: &Look, reach: Reach) -> Dress {
        let (bar, sidebar) = (Tint::of(look), Tint::of(look.ink()));
        Dress {
            bar,
            sidebar: Some(sidebar).filter(|sidebar| sidebar.tone != bar.tone),
            shade: Some((sidebar.tone, reach)),
        }
    }
}

#[derive(Default)]
pub(super) struct Wardrobe {
    of: Option<&'static str>,
    veil: Option<Veil>,
    cover: Option<(Tone, Cover)>,
    worn: Option<(Dress, [f32; 2])>,
    frosts: HashMap<Tone, Rc<Sheet>>,
    shade: Option<Rc<Sheet>>,
}

fn pour(sheet: Option<Rc<Sheet>>, bytes: &[u8], window: &mut Window) -> Option<Rc<Sheet>> {
    match sheet {
        Some(sheet) => {
            sheet.refill(bytes, window);
            Some(sheet)
        }
        None => Sheet::new(VEIL, bytes, window),
    }
}

impl Wardrobe {
    pub(super) fn suits(&self, background: &str) -> bool {
        self.of == Some(background)
    }

    pub(super) fn take(&mut self, background: &'static str, veil: Veil) {
        self.of = Some(background);
        self.veil = Some(veil);
        self.cover = None;
        self.worn = None;
    }

    pub(super) fn wear(&mut self, dress: Dress, size: [f32; 2], window: &mut Window) {
        let Some(veil) = self.veil.as_ref() else {
            return;
        };
        let worn = self.worn.replace((dress, size));
        if worn == Some((dress, size)) {
            return;
        }
        let tints = [Some(dress.bar), dress.sidebar];
        if worn.is_none_or(|(worn, _)| [Some(worn.bar), worn.sidebar] != tints) {
            self.frosts
                .retain(|tone, _| tints.iter().flatten().any(|tint| tint.tone == *tone));
            for Tint { tone, color } in tints.into_iter().flatten() {
                let kept = self.frosts.remove(&tone);
                if let Some(sheet) = pour(kept, &veil.frost(tone, color), window) {
                    hang(window, tone, &sheet);
                    self.frosts.insert(tone, sheet);
                }
            }
        }
        self.shade = dress.shade.and_then(|(tone, reach)| {
            if self.cover.as_ref().is_none_or(|(of, _)| *of != tone) {
                self.cover = Some((tone, veil.cover(tone)));
            }
            let (_, cover) = self.cover.as_ref()?;
            pour(self.shade.take(), &cover.shade(reach, size), window)
        });
    }

    pub(super) fn shade(&self) -> Option<Rc<Sheet>> {
        self.shade.clone()
    }
}

fn hang(window: &Window, tone: Tone, sheet: &Rc<Sheet>) {
    let key = (window.window_handle().window_id(), tone);
    FROSTS.with_borrow_mut(|frosts| {
        frosts.retain(|_, sheets| {
            sheets.retain(|sheet| sheet.strong_count() > 0);
            !sheets.is_empty()
        });
        let sheets = frosts.entry(key).or_default();
        if !sheets
            .iter()
            .any(|known| std::ptr::eq(known.as_ptr(), Rc::as_ptr(sheet)))
        {
            sheets.push(Rc::downgrade(sheet));
        }
    });
}

fn hung(window: &Window, tone: Tone) -> Option<Rc<Sheet>> {
    let key = (window.window_handle().window_id(), tone);
    FROSTS.with_borrow(|frosts| frosts.get(&key)?.iter().rev().find_map(Weak::upgrade))
}

pub fn frost(look: &Look, radius: f32) -> AnyElement {
    let Tint { tone, color } = Tint::of(look);
    let pane = canvas(
        |_, _, _| (),
        move |bounds, (), window, _| match hung(window, tone) {
            Some(sheet) => sheet.paint(super::whole(window), window),
            None => window.paint_quad(fill(bounds, hsla(color))),
        },
    )
    .size_full();
    div()
        .absolute()
        .inset_0()
        .child(crate::primitives::plugin_surface::rounded_clip_frame(
            Corners::all(radius),
            pane.into_any_element(),
        ))
        .into_any_element()
}
