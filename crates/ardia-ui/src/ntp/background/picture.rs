use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use ardia_theme::new_tab_background::{Background, Category, Raster, THUMBNAIL_SECONDS};
use gpui::{Context, Window};

use super::sheet::Sheet;

pub(super) const STEP_TICK: Duration = Duration::from_millis(30);
const LONGEST_TICK: Duration = Duration::from_millis(100);
const SETTLE: Duration = Duration::from_millis(120);
const PREVIEW_SIDE: usize = 96;

thread_local! {
    static SECONDS: Cell<f64> = const { Cell::new(THUMBNAIL_SECONDS) };
    static LAST_STILL: RefCell<Option<Rc<Sheet>>> = const { RefCell::new(None) };
}

type Shape = (&'static str, Raster);

struct Drawn {
    background: &'static Background,
    raster: Raster,
    bytes: Vec<u8>,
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
        }
    }
}

#[derive(Default)]
pub(super) struct Picture {
    sheet: Option<Rc<Sheet>>,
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
            return self.sheet.clone();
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
        self.sheet.clone()
    }

    fn take(&mut self, drawn: Drawn, window: &mut Window) {
        let same = self
            .sheet
            .as_ref()
            .filter(|sheet| sheet.shows(drawn.background, drawn.raster));
        if let Some(sheet) = same {
            sheet.refill(&drawn.bytes, window);
        } else {
            self.replace(drawn.background, drawn.raster, &drawn.bytes, window);
            if drawn.background.category == Category::Still {
                LAST_STILL.set(self.sheet.clone());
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
        self.sheet = Sheet::new(background, raster, bytes, window);
        self.refused = self.wanted.filter(|_| self.sheet.is_none());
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
        let shown = self
            .sheet
            .as_ref()
            .is_some_and(|sheet| sheet.background == background.id);
        if !shown {
            let bytes = std::mem::take(&mut self.spare);
            self.take(Drawn::at(background, raster, seconds, bytes), window);
        }
        let resized = self
            .sheet
            .as_ref()
            .is_some_and(|sheet| sheet.pixels != raster.size());
        if self.drawing || self.sheet.is_none() || !(moving || resized) {
            return;
        }
        self.drawing = true;
        let bytes = std::mem::take(&mut self.spare);
        cx.spawn(async move |picture, cx| {
            let drawn = cx
                .background_executor()
                .spawn(async move { Drawn::at(background, raster, seconds, bytes) })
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
        let sharp = |sheet: &Option<Rc<Sheet>>| {
            sheet
                .as_ref()
                .is_some_and(|sheet| sheet.shows(background, raster))
        };
        if sharp(&self.sheet) {
            return;
        }
        let kept = LAST_STILL.with_borrow(|kept| kept.clone().filter(|_| sharp(kept)));
        if kept.is_some() {
            self.sheet = kept;
            return;
        }
        let resizing = self
            .sheet
            .as_ref()
            .is_some_and(|sheet| sheet.background == background.id);
        if !resizing {
            let small = raster.within(PREVIEW_SIDE);
            let bytes = background.render(small, THUMBNAIL_SECONDS);
            self.replace(background, small, &bytes, window);
        }
        if self.drawing || self.sheet.is_none() {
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
