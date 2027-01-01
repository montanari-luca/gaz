use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use ardia_theme::new_tab_background::{Background, Category, Raster, THUMBNAIL_SECONDS, Veil};
use gpui::{Context, Window};

use super::dress::{Dress, Wardrobe};
use super::sheet::Sheet;

pub(super) const STEP_TICK: Duration = Duration::from_millis(30);
const LONGEST_TICK: Duration = Duration::from_millis(100);
const SETTLE: Duration = Duration::from_millis(120);
const PREVIEW_SIDE: usize = 96;
const STEPS_PER_VEIL: u32 = 4;

thread_local! {
    static SECONDS: Cell<f64> = const { Cell::new(THUMBNAIL_SECONDS) };
    static LAST_STILL: RefCell<Option<Shown>> = const { RefCell::new(None) };
}

type Shape = (&'static str, Raster);

#[derive(Clone)]
struct Shown {
    background: &'static str,
    sheet: Rc<Sheet>,
}

impl Shown {
    fn is(&self, background: &Background, raster: Raster) -> bool {
        self.background == background.id && self.sheet.pixels == raster.size()
    }
}

struct Drawn {
    background: &'static Background,
    raster: Raster,
    bytes: Vec<u8>,
    veil: Option<Veil>,
}

impl Drawn {
    fn at(
        background: &'static Background,
        raster: Raster,
        seconds: f64,
        mut bytes: Vec<u8>,
    ) -> Self {
        bytes.resize(raster.bytes(), 0);
        background.render_into(raster, seconds, &mut bytes);
        Drawn {
            background,
            raster,
            bytes,
            veil: None,
        }
    }

    fn with_veil(mut self, seconds: f64) -> Self {
        self.veil = Some(self.background.veil(self.raster.aspect, seconds));
        self
    }
}

#[derive(Default)]
pub(super) struct Picture {
    shown: Option<Shown>,
    wardrobe: Wardrobe,
    steps: u32,
    wanted: Option<Shape>,
    refused: Option<Shape>,
    seconds: Option<f64>,
    ready: Option<Drawn>,
    spare: Vec<u8>,
    drawing: bool,
    moved: Option<Instant>,
}

impl Picture {
    pub(super) fn show(
        &mut self,
        background: &'static Background,
        raster: Raster,
        moving: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Rc<Sheet>> {
        self.wanted = Some((background.id, raster));
        if self.refused == self.wanted {
            return self.sheet();
        }
        if let Some(drawn) = self.ready.take()
            && drawn.background.id == background.id
        {
            self.take(drawn, window);
        }
        match background.category {
            Category::Animated => self.animate(background, raster, moving, window, cx),
            Category::Still => self.settle(background, raster, window, cx),
        }
        self.sheet()
    }

    pub(super) fn dressed(
        &mut self,
        dress: Dress,
        size: [f32; 2],
        window: &mut Window,
    ) -> Option<Rc<Sheet>> {
        self.wardrobe.wear(dress, size, window);
        self.wardrobe.shade()
    }

    fn sheet(&self) -> Option<Rc<Sheet>> {
        self.shown.as_ref().map(|shown| Rc::clone(&shown.sheet))
    }

    fn take(&mut self, mut drawn: Drawn, window: &mut Window) {
        if let Some(veil) = drawn.veil.take() {
            self.wardrobe.take(drawn.background.id, veil);
        }
        let same = self
            .shown
            .as_ref()
            .filter(|shown| shown.is(drawn.background, drawn.raster));
        if let Some(shown) = same {
            shown.sheet.refill(&drawn.bytes, window);
        } else {
            self.replace(drawn.background, drawn.raster, &drawn.bytes, window);
            if drawn.background.category == Category::Still {
                LAST_STILL.set(self.shown.clone());
            }
        }
        self.spare = match drawn.background.category {
            Category::Animated => drawn.bytes,
            Category::Still => Vec::new(),
        };
    }

    fn replace(
        &mut self,
        background: &'static Background,
        raster: Raster,
        bytes: &[u8],
        window: &mut Window,
    ) {
        self.shown = Sheet::new(raster.size(), bytes, window).map(|sheet| Shown {
            background: background.id,
            sheet,
        });
        self.refused = self.wanted.filter(|_| self.shown.is_none());
    }

    fn animate(
        &mut self,
        background: &'static Background,
        raster: Raster,
        moving: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = crate::sidebar::motion_clock::now();
        let passed = self
            .moved
            .filter(|_| moving)
            .map_or(Duration::ZERO, |last| now.saturating_duration_since(last))
            .min(LONGEST_TICK);
        self.moved = moving.then_some(now);
        let seconds = self.seconds.unwrap_or_else(|| SECONDS.get()) + passed.as_secs_f64();
        self.seconds = Some(seconds);
        SECONDS.set(seconds);
        let begun = self
            .shown
            .as_ref()
            .is_some_and(|shown| shown.background == background.id);
        if !begun {
            let bytes = std::mem::take(&mut self.spare);
            let drawn = Drawn::at(background, raster, seconds, bytes).with_veil(seconds);
            self.take(drawn, window);
        }
        let resized = self
            .shown
            .as_ref()
            .is_some_and(|shown| shown.sheet.pixels != raster.size());
        if self.drawing || self.shown.is_none() || !(moving || resized) {
            return;
        }
        self.drawing = true;
        self.steps = self.steps.wrapping_add(1);
        let veiled = resized || self.steps.is_multiple_of(STEPS_PER_VEIL);
        let bytes = std::mem::take(&mut self.spare);
        cx.spawn(async move |picture, cx| {
            let drawn = cx
                .background_executor()
                .spawn(async move {
                    let drawn = Drawn::at(background, raster, seconds, bytes);
                    if veiled {
                        drawn.with_veil(seconds)
                    } else {
                        drawn
                    }
                })
                .await;
            let _ = picture.update(cx, |picture, cx| {
                picture.drawing = false;
                picture.ready = Some(drawn);
                let replaced = picture.wanted.is_none_or(|(id, _)| id != background.id);
                if !moving || replaced {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn settle(
        &mut self,
        background: &'static Background,
        raster: Raster,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.moved = None;
        if !self.wardrobe.suits(background.id) {
            let veil = background.veil(raster.aspect, THUMBNAIL_SECONDS);
            self.wardrobe.take(background.id, veil);
        }
        let sharp = |shown: &Shown| shown.is(background, raster);
        if self.shown.as_ref().is_some_and(sharp) {
            return;
        }
        let kept = LAST_STILL.with_borrow(|kept| kept.clone().filter(sharp));
        if kept.is_some() {
            self.shown = kept;
            return;
        }
        let resizing = self
            .shown
            .as_ref()
            .is_some_and(|shown| shown.background == background.id);
        if !resizing {
            let small = raster.within(PREVIEW_SIDE);
            let bytes = background.render(small, THUMBNAIL_SECONDS);
            self.replace(background, small, &bytes, window);
        }
        if self.drawing || self.shown.is_none() {
            return;
        }
        self.drawing = true;
        cx.spawn(async move |picture, cx| {
            if resizing {
                cx.background_executor().timer(SETTLE).await;
            }
            let Ok(wanted) = picture.read_with(cx, |picture, _| picture.wanted) else {
                return;
            };
            let drawn = match wanted {
                Some((id, raster)) if id == background.id => Some(
                    cx.background_executor()
                        .spawn(async move {
                            Drawn::at(background, raster, THUMBNAIL_SECONDS, Vec::new())
                                .with_veil(THUMBNAIL_SECONDS)
                        })
                        .await,
                ),
                _ => None,
            };
            let _ = picture.update(cx, |picture, cx| {
                picture.drawing = false;
                picture.ready = drawn;
                cx.notify();
            });
        })
        .detach();
    }
}
