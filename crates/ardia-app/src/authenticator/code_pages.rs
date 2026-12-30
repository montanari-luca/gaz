use std::collections::HashMap;

use ardia_state::TabId;
use ardia_ui::site::model::SelectionRect;
use parking_lot::Mutex;
use serde_json::Value;

use crate::file_arms::Document;

const FARTHEST: f64 = 1_000_000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CodeField {
    pub rect: SelectionRect,
    pub filled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Heard {
    Idle,
    Nothing,
    Field(CodeField),
}

#[derive(Debug)]
struct Page {
    document: Document,
    turn: u64,
    field: Option<CodeField>,
    put_aside: bool,
}

#[derive(Default)]
struct Pages {
    turns: u64,
    open: HashMap<TabId, Page>,
}

#[derive(Default)]
pub struct CodePages(Mutex<Pages>);

fn rect_of(field: &Value) -> Option<SelectionRect> {
    let side = |name: &str| {
        let value = field.get(name)?.as_f64()?;
        (value.is_finite() && value.abs() < FARTHEST).then_some(value as f32)
    };
    let rect = SelectionRect {
        x: side("x")?,
        y: side("y")?,
        width: side("w")?,
        height: side("h")?,
    };
    (rect.width > 0.0 && rect.height > 0.0).then_some(rect)
}

pub fn heard(answer: &Value) -> Option<Heard> {
    let Some(field) = answer.get("field") else {
        let nothing_new = answer.get("idle").or_else(|| answer.get("replaced"));
        return nothing_new.map(|_| Heard::Idle);
    };
    if field.is_null() {
        return Some(Heard::Nothing);
    }
    Some(Heard::Field(CodeField {
        rect: rect_of(field)?,
        filled: field.get("filled")?.as_bool()?,
    }))
}

impl CodePages {
    pub fn begin(&self, tab: &TabId, document: Document) -> Option<u64> {
        let mut pages = self.0.lock();
        if pages
            .open
            .get(tab)
            .is_some_and(|page| page.document == document)
        {
            return None;
        }
        pages.turns += 1;
        let turn = pages.turns;
        let page = Page {
            document,
            turn,
            field: None,
            put_aside: false,
        };
        pages.open.insert(tab.clone(), page);
        Some(turn)
    }

    pub fn note(&self, tab: &TabId, turn: u64, heard: Heard) -> Option<bool> {
        let mut pages = self.0.lock();
        let page = pages.open.get_mut(tab).filter(|page| page.turn == turn)?;
        let field = match heard {
            Heard::Idle => return Some(false),
            Heard::Nothing => None,
            Heard::Field(field) => Some(field),
        };
        let changed = page.field != field;
        page.field = field;
        Some(changed)
    }

    pub fn listening(&self, tab: &TabId, turn: u64) -> bool {
        let pages = self.0.lock();
        pages.open.get(tab).is_some_and(|page| page.turn == turn)
    }

    pub fn end(&self, tab: &TabId, turn: u64) -> bool {
        let mut pages = self.0.lock();
        let ours = pages.open.get(tab).is_some_and(|page| page.turn == turn);
        ours && pages
            .open
            .remove(tab)
            .is_some_and(|page| page.field.is_some())
    }

    pub fn forget(&self, tab: &TabId) -> bool {
        let page = self.0.lock().open.remove(tab);
        page.is_some_and(|page| page.field.is_some())
    }

    pub fn put_aside(&self, tab: &TabId) -> bool {
        let mut pages = self.0.lock();
        let Some(page) = pages.open.get_mut(tab) else {
            return false;
        };
        !std::mem::replace(&mut page.put_aside, true)
    }

    pub fn offered(&self, tab: &TabId, now: &Document) -> Option<SelectionRect> {
        let pages = self.0.lock();
        let page = pages.open.get(tab)?;
        let field = page.field.filter(|field| !field.filled)?;
        (page.document == *now && !page.put_aside).then_some(field.rect)
    }
}
