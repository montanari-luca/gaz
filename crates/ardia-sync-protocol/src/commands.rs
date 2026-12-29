pub mod ledger;
#[cfg(test)]
mod ledger_tests;

use serde_json::{Map, Value, json};

use crate::drops::is_uuid;
use crate::place::{PLACE, Place};
use crate::tabs::{MAX_DEVICE_TABS, sendable_url};

pub const COMMAND: &str = "cmd:";
pub const TAKES_COMMANDS: &str = "cmd";
pub const LIVES_MS: i64 = 10 * 60_000;
pub const CLOCKS_DIFFER_MS: i64 = 2 * 60_000;
pub const OWN_KEPT_MS: i64 = 86_400_000;
pub const OTHERS_KEPT_MS: i64 = 30 * 86_400_000;
const MAX_ID: usize = 256;

pub const UNSAVED_WORK: &str = r#"(() => {
  const fields = Array.from(document.querySelectorAll("input:not([type=hidden]):not([type=password]):not([type=submit]):not([type=button]), textarea, select"));
  const isOff = (o) => o.disabled || (o.parentElement.tagName === "OPTGROUP" && o.parentElement.disabled);
  const repicked = (f) => {
    const options = Array.from(f.options);
    const marked = options.filter((o) => o.defaultSelected);
    if (f.multiple || f.size > 1 || marked.length) return options.some((o) => o.selected !== (f.multiple ? o.defaultSelected : o === marked.at(-1)));
    return ![options.find((o) => !o.disabled), options.find((o) => !isOff(o))].includes(options.find((o) => o.selected));
  };
  const changed = (f) => f.type === "checkbox" || f.type === "radio" ? f.checked !== f.defaultChecked : f.tagName === "SELECT" ? repicked(f) : f.value !== f.defaultValue;
  const editing = document.activeElement && document.activeElement.isContentEditable;
  return fields.some(changed) || !!editing;
})()"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Verb {
    Close,
    Bring,
    Place,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Stay {
    Gone,
    Pinned,
    Unsaved,
    Call,
    Download,
    Program,
    Shared,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct PageAnswer {
    pub stay: Option<Stay>,
    pub place: Option<Place>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Command {
    pub to: String,
    pub from: String,
    pub at: i64,
    pub verb: Verb,
    pub pages: Vec<String>,
    pub answer: Option<Vec<PageAnswer>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabCommand {
    pub key: String,
    pub command: Command,
}

#[must_use]
pub fn new_key() -> String {
    format!("{COMMAND}{}", uuid::Uuid::new_v4().hyphenated())
}

impl Verb {
    const ALL: [Verb; 3] = [Verb::Close, Verb::Bring, Verb::Place];

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Verb::Close => "close",
            Verb::Bring => "bring",
            Verb::Place => "place",
        }
    }

    #[must_use]
    pub fn closes(self) -> bool {
        self != Verb::Place
    }

    #[must_use]
    pub fn can_ask_for(self, pages: &[String]) -> bool {
        let most = if self.closes() { MAX_DEVICE_TABS } else { 1 };
        (1..=most).contains(&pages.len()) && pages.iter().all(|page| sendable_url(page))
    }
}

impl Stay {
    pub const ALL: [Stay; 7] = [
        Stay::Gone,
        Stay::Pinned,
        Stay::Unsaved,
        Stay::Call,
        Stay::Download,
        Stay::Program,
        Stay::Shared,
    ];

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Stay::Gone => "gone",
            Stay::Pinned => "pinned",
            Stay::Unsaved => "unsaved",
            Stay::Call => "call",
            Stay::Download => "download",
            Stay::Program => "program",
            Stay::Shared => "shared",
        }
    }
}

#[must_use]
pub fn is_command_key(key: &str) -> bool {
    key.strip_prefix(COMMAND).is_some_and(is_uuid)
}

impl PageAnswer {
    #[must_use]
    pub fn stays(why: Stay) -> Self {
        Self {
            stay: Some(why),
            place: None,
        }
    }

    #[must_use]
    pub fn is_still_open(&self) -> bool {
        self.stay.is_some_and(|why| why != Stay::Gone)
    }

    fn from_value(value: &Value) -> Option<Self> {
        let fields = value.as_object()?;
        let stay = match fields.get("k") {
            None => None,
            Some(name) => {
                let name = name.as_str()?;
                Some(Stay::ALL.into_iter().find(|why| why.name() == name)?)
            }
        };
        Some(Self {
            stay,
            place: Place::from_value(fields.get(PLACE)),
        })
    }

    fn to_value(&self) -> Value {
        let mut fields = Map::new();
        if let Some(why) = self.stay {
            fields.insert("k".into(), why.name().into());
        }
        if let Some(place) = &self.place {
            fields.insert(PLACE.into(), place.to_value());
        }
        Value::Object(fields)
    }
}

#[must_use]
pub fn answers_to_value(answers: &[PageAnswer]) -> Value {
    answers.iter().map(PageAnswer::to_value).collect()
}

#[must_use]
pub fn answers_from_value(value: &Value) -> Option<Vec<PageAnswer>> {
    let answers = value.as_array()?;
    if answers.len() > MAX_DEVICE_TABS {
        return None;
    }
    answers.iter().map(PageAnswer::from_value).collect()
}

impl Command {
    #[must_use]
    pub fn from_value(key: &str, value: &Value) -> Option<Self> {
        let fields = value.as_object()?;
        let device = |name: &str| {
            let id = fields.get(name)?.as_str()?;
            (!id.is_empty() && id.len() <= MAX_ID).then(|| id.to_owned())
        };
        let verb = fields.get("do")?.as_str()?;
        let verb = Verb::ALL.into_iter().find(|one| one.name() == verb)?;
        let pages = fields.get("p")?.as_array()?;
        let most = if verb.closes() { MAX_DEVICE_TABS } else { 1 };
        if !is_command_key(key) || !(1..=most).contains(&pages.len()) {
            return None;
        }
        let pages: Vec<String> = pages
            .iter()
            .map(|page| {
                let page = page.as_str()?;
                sendable_url(page).then(|| page.to_owned())
            })
            .collect::<Option<_>>()?;
        let answer = match fields.get("a") {
            None => None,
            Some(answer) => {
                let answer = answers_from_value(answer)?;
                (answer.len() == pages.len()).then_some(Some(answer))?
            }
        };
        let (to, from) = (device("to")?, device("from")?);
        (to != from).then_some(Self {
            to,
            from,
            at: fields.get("at")?.as_i64()?,
            verb,
            pages,
            answer,
        })
    }

    #[must_use]
    pub fn to_value(&self) -> Value {
        let mut value = json!({
            "to": self.to,
            "from": self.from,
            "at": self.at,
            "do": self.verb.name(),
            "p": self.pages,
        });
        if let (Some(fields), Some(answer)) = (value.as_object_mut(), &self.answer) {
            fields.insert("a".into(), answers_to_value(answer));
        }
        value
    }

    #[must_use]
    pub fn is_due(&self, now: i64) -> bool {
        let age = now.saturating_sub(self.at);
        self.answer.is_none() && (-CLOCKS_DIFFER_MS..LIVES_MS).contains(&age)
    }

    #[must_use]
    pub fn is_given_up(&self, now: i64) -> bool {
        !(-CLOCKS_DIFFER_MS..LIVES_MS + CLOCKS_DIFFER_MS).contains(&now.saturating_sub(self.at))
    }

    #[must_use]
    pub fn is_left_over(&self, me: &str, now: i64) -> bool {
        let kept = if self.to == me || self.from == me {
            OWN_KEPT_MS
        } else {
            OTHERS_KEPT_MS
        };
        now.abs_diff(self.at) > kept.unsigned_abs()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const KEY: &str = "cmd:00000000-0000-4000-8000-000000000001";
    const AT: i64 = 1_700_000_000_000;

    fn command(verb: Verb, pages: &[&str]) -> Command {
        Command {
            to: "B".into(),
            from: "A".into(),
            at: AT,
            verb,
            pages: pages.iter().map(|page| (*page).to_owned()).collect(),
            answer: None,
        }
    }

    #[test]
    fn a_command_and_its_answer_read_back_as_written() {
        let place = Place {
            scrolled: 640,
            room: 5_000,
            line: "A line".into(),
            seconds: 95,
        };
        for verb in Verb::ALL {
            let asked = command(verb, &["https://a.example/"]);
            assert_eq!(
                Command::from_value(KEY, &asked.to_value()),
                Some(asked.clone())
            );
            let mut answers: Vec<PageAnswer> =
                Stay::ALL.into_iter().map(PageAnswer::stays).collect();
            answers.push(PageAnswer {
                stay: None,
                place: Some(place.clone()),
            });
            answers.push(PageAnswer::default());
            for one in answers {
                let answered = Command {
                    answer: Some(vec![one]),
                    ..asked.clone()
                };
                let read = Command::from_value(KEY, &answered.to_value());
                assert_eq!(read, Some(answered));
            }
        }
    }

    #[test]
    fn a_command_that_breaks_any_rule_is_refused() {
        let whole = command(Verb::Bring, &["https://a.example/", "http://b.example/"]).to_value();
        let is_read = |value: &Value| Command::from_value(KEY, value).is_some();
        assert!(is_read(&whole));
        let many: Vec<String> = (0..=MAX_DEVICE_TABS)
            .map(|n| format!("https://a.example/{n}"))
            .collect();
        for (field, bad) in [
            ("to", json!("")),
            ("to", json!("A")),
            ("to", json!("x".repeat(MAX_ID + 1))),
            ("from", json!(7)),
            ("at", json!("now")),
            ("at", json!(1.5)),
            ("do", json!("format")),
            ("do", json!("place")),
            ("p", json!([])),
            ("p", json!(many)),
            ("p", json!(["https://a.example/", 7])),
            ("p", json!(["https://a.example/", "file:///etc/passwd"])),
            ("p", json!(["https://a.example/", "javascript:alert(1)"])),
            ("p", json!("https://a.example/")),
            ("a", json!([{}])),
            ("a", json!([{}, {}, {}])),
            ("a", json!([{}, { "k": "burned" }])),
            ("a", json!([{}, "gone"])),
            ("a", json!(null)),
        ] {
            let mut value = whole.clone();
            value.as_object_mut().unwrap().insert(field.into(), bad);
            assert!(!is_read(&value), "{value}");
        }
        for field in ["to", "from", "at", "do", "p"] {
            let mut value = whole.clone();
            value.as_object_mut().unwrap().remove(field);
            assert!(!is_read(&value), "without {field}");
        }
        for key in ["cmd:", "cmd:1", "drop:00000000-0000-4000-8000-000000000001"] {
            assert_eq!(Command::from_value(key, &whole), None, "{key}");
        }
        assert!(!is_read(&json!("close")));
    }

    #[test]
    fn it_is_due_for_ten_minutes_and_only_given_up_after_that() {
        let asked = command(Verb::Close, &["https://a.example/"]);
        let minute = 60_000;
        for (minutes, due, given_up) in [
            (-3, false, true),
            (-2, true, false),
            (0, true, false),
            (9, true, false),
            (10, false, false),
            (11, false, false),
            (12, false, true),
            (100_000, false, true),
        ] {
            let now = AT + minutes * minute;
            assert_eq!(asked.is_due(now), due, "{minutes}");
            assert_eq!(asked.is_given_up(now), given_up, "{minutes}");
            assert!(!(due && given_up));
        }
        let answered = Command {
            answer: Some(vec![PageAnswer::default()]),
            ..asked.clone()
        };
        assert!(!answered.is_due(AT));
        for (me, day, left_over) in [
            ("A", 1, false),
            ("B", 2, true),
            ("B", -2, true),
            ("C", 2, false),
            ("C", 31, true),
        ] {
            let now = AT + day * OWN_KEPT_MS;
            assert_eq!(asked.is_left_over(me, now), left_over, "{me} {day}");
        }
    }
}
