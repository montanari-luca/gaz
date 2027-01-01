use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use ardia_theme::RgbaColor;
use ardia_theme::new_tab_background::{Cover, Tone, VEIL, Veil};
use gpui::{
    AnyElement, Corners, IntoElement, ParentElement, Styled, Window, WindowId, canvas, div, fill,
};

use super::sheet::Sheet;
use crate::look::Look;
use crate::primitives::theme_bridge::{hsla, theme_color};

type Frosts = HashMap<(WindowId, Surface), Vec<Weak<Sheet>>>;

thread_local! {
    static FROSTS: RefCell<Frosts> = RefCell::new(HashMap::new());
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Surface {
    Panel,
    Window,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Glaze {
    surface: Surface,
    tone: Tone,
    tint: [RgbaColor; 2],
}

impl Glaze {
    fn of(surface: Surface, look: &Look) -> Glaze {
        let (tone, tint) = match surface {
            Surface::Panel => (Tone::of(look.dark), [theme_color(look.p.ntp_bar); 2]),
            Surface::Window => (Tone::of(look.ink().dark), look.surface().theme.window_tint),
        };
        Glaze {
            surface,
            tone,
            tint: tint.map(RgbaColor::opaque),
        }
    }

    fn pixels(&self, veil: &Veil) -> Vec<u8> {
        match self.surface {
            Surface::Panel => veil.frost(self.tone, self.tint[0]),
            Surface::Window => veil.ground(self.tone, self.tint),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Dress {
    panel: Glaze,
    window: Option<Glaze>,
    shade: Option<(Tone, f32)>,
}

impl Dress {
    pub(super) fn pane(look: &Look) -> Dress {
        Dress {
            panel: Glaze::of(Surface::Panel, look),
            window: None,
            shade: None,
        }
    }

    pub(super) fn window(look: &Look, toolbar_bottom: f32) -> Dress {
        Dress {
            panel: Glaze::of(Surface::Panel, look.surface()),
            window: Some(Glaze::of(Surface::Window, look)),
            shade: look
                .picture()
                .map(|picture| (picture.chrome, toolbar_bottom)),
        }
    }

    fn glazes(&self) -> [Option<Glaze>; 2] {
        [Some(self.panel), self.window]
    }
}

#[derive(Default)]
pub(super) struct Wardrobe {
    of: Option<&'static str>,
    veil: Option<Veil>,
    cover: Option<(Tone, Cover)>,
    worn: Option<(Dress, [f32; 2])>,
    frosts: HashMap<Surface, Rc<Sheet>>,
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
        let glazes = dress.glazes();
        if worn.is_none_or(|(worn, _)| worn.glazes() != glazes) {
            self.frosts
                .retain(|surface, _| glazes.iter().flatten().any(|at| at.surface == *surface));
            for glaze in glazes.into_iter().flatten() {
                let kept = self.frosts.remove(&glaze.surface);
                if let Some(sheet) = pour(kept, &glaze.pixels(veil), window) {
                    hang(window, glaze.surface, &sheet);
                    self.frosts.insert(glaze.surface, sheet);
                }
            }
        }
        self.shade = dress.shade.and_then(|(tone, top)| {
            if self.cover.as_ref().is_none_or(|(of, _)| *of != tone) {
                self.cover = Some((tone, veil.cover(tone)));
            }
            let (_, cover) = self.cover.as_ref()?;
            pour(self.shade.take(), &cover.shade(top, size), window)
        });
    }

    pub(super) fn shade(&self) -> Option<Rc<Sheet>> {
        self.shade.clone()
    }
}

fn hang(window: &Window, surface: Surface, sheet: &Rc<Sheet>) {
    let key = (window.window_handle().window_id(), surface);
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

fn hung(window: &Window, surface: Surface) -> Option<Rc<Sheet>> {
    let key = (window.window_handle().window_id(), surface);
    FROSTS.with_borrow(|frosts| frosts.get(&key)?.iter().rev().find_map(Weak::upgrade))
}

pub fn frost(surface: Surface, look: &Look, radius: f32) -> AnyElement {
    let plain = hsla(Glaze::of(surface, look).tint[0]);
    let pane = canvas(
        |_, _, _| (),
        move |bounds, (), window, _| match hung(window, surface) {
            Some(sheet) => sheet.paint(super::whole(window), window),
            None => window.paint_quad(fill(bounds, plain)),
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
