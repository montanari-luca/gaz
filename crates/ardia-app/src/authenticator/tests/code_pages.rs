use ardia_state::TabId;
use ardia_ui::site::model::SelectionRect;
use serde_json::json;

use crate::authenticator::code_pages::{CodeField, CodePages, Heard, heard};
use crate::file_arms::Document;

const BOX: SelectionRect = SelectionRect {
    x: 10.0,
    y: 20.0,
    width: 200.0,
    height: 40.0,
};

fn document(count: i32) -> Document {
    Document {
        engine_tab: 7,
        count,
        origin: "https://github.com".to_owned(),
    }
}

fn field(filled: bool) -> Heard {
    Heard::Field(CodeField { rect: BOX, filled })
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Load(i32),
    Hear { late: bool, heard: Heard },
    End { late: bool },
    PutAside,
    Forget,
}

fn steps() -> Vec<Step> {
    let mut steps = vec![Step::Load(1), Step::Load(2), Step::PutAside, Step::Forget];
    for late in [false, true] {
        steps.push(Step::End { late });
        for heard in [field(false), field(true), Heard::Nothing, Heard::Idle] {
            steps.push(Step::Hear { late, heard });
        }
    }
    steps
}

#[derive(Default)]
struct Expected {
    document: Option<i32>,
    shown: bool,
    aside: bool,
    turns: Vec<u64>,
}

impl Expected {
    fn turn(&self, late: bool) -> Option<u64> {
        self.turns.iter().rev().nth(usize::from(late)).copied()
    }

    fn close(&mut self) {
        self.document = None;
        self.shown = false;
        self.aside = false;
    }

    fn take(&mut self, step: Step, pages: &CodePages, tab: &TabId) {
        match step {
            Step::Load(count) => {
                let turn = pages.begin(tab, document(count));
                assert_eq!(turn.is_some(), self.document != Some(count));
                if let Some(turn) = turn {
                    assert!(self.turns.iter().all(|known| *known < turn));
                    self.close();
                    self.document = Some(count);
                    self.turns.push(turn);
                }
            }
            Step::Hear { late, heard } => {
                let Some(turn) = self.turn(late) else {
                    return;
                };
                let current = !late && self.document.is_some();
                assert_eq!(pages.note(tab, turn, heard).is_some(), current);
                if current && heard != Heard::Idle {
                    self.shown = heard == field(false);
                }
            }
            Step::End { late } => {
                let Some(turn) = self.turn(late) else {
                    return;
                };
                pages.end(tab, turn);
                if !late {
                    self.close();
                }
            }
            Step::PutAside => {
                pages.put_aside(tab);
                self.aside = self.document.is_some();
            }
            Step::Forget => {
                pages.forget(tab);
                self.close();
            }
        }
    }
}

#[test]
fn a_code_is_offered_only_on_the_page_that_showed_its_box_in_every_order_of_events() {
    let tab = TabId::from("tab");
    let steps = steps();
    let depth = 5;
    let mut walked = 0u32;
    for walk in 0..steps.len().pow(depth) {
        let pages = CodePages::default();
        let mut expected = Expected::default();
        let mut rest = walk;
        for _ in 0..depth {
            expected.take(steps[rest % steps.len()], &pages, &tab);
            rest /= steps.len();
            for count in [1, 2] {
                let offered = pages.offered(&tab, &document(count)).is_some();
                let wanted = expected.document == Some(count) && expected.shown && !expected.aside;
                assert_eq!(offered, wanted, "walk {walk}, page {count}");
            }
        }
        walked += 1;
    }
    assert_eq!(walked, 14u32.pow(depth));
}

#[test]
fn another_tab_or_address_never_sees_the_offer() {
    let pages = CodePages::default();
    let tab = TabId::from("tab");
    let turn = pages.begin(&tab, document(1)).expect("the page is new");
    pages.note(&tab, turn, field(false));
    assert_eq!(pages.offered(&tab, &document(1)), Some(BOX));
    assert_eq!(pages.offered(&TabId::from("other"), &document(1)), None);
    let elsewhere = Document {
        origin: "https://github.com.example".to_owned(),
        ..document(1)
    };
    assert_eq!(pages.offered(&tab, &elsewhere), None);
    let recycled = Document {
        engine_tab: 8,
        ..document(1)
    };
    assert_eq!(pages.offered(&tab, &recycled), None);
}

#[test]
fn a_page_can_only_describe_a_box_of_a_believable_size() {
    let good = json!({"field": {"x": 1, "y": -2.5, "w": 3, "h": 4, "filled": false}});
    let rect = SelectionRect {
        x: 1.0,
        y: -2.5,
        width: 3.0,
        height: 4.0,
    };
    let field = CodeField {
        rect,
        filled: false,
    };
    assert_eq!(heard(&good), Some(Heard::Field(field)));
    assert_eq!(heard(&json!({"field": null})), Some(Heard::Nothing));
    assert_eq!(heard(&json!({"idle": true})), Some(Heard::Idle));
    assert_eq!(heard(&json!({"replaced": true})), Some(Heard::Idle));
    for bad in [
        json!(null),
        json!({}),
        json!({"field": 3}),
        json!({"field": {"x": 1, "y": 2, "w": 3, "h": 4}}),
        json!({"field": {"x": 1, "y": 2, "w": 0, "h": 4, "filled": false}}),
        json!({"field": {"x": 1e300, "y": 2, "w": 3, "h": 4, "filled": false}}),
        json!({"field": {"x": "1", "y": 2, "w": 3, "h": 4, "filled": false}}),
    ] {
        assert_eq!(heard(&bad), None, "{bad}");
    }
}
