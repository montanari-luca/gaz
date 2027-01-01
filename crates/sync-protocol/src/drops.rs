pub mod carry;
pub mod ledger;
mod parcel;
pub mod shelf;
mod steps;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]
mod ledger_tests;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]
mod quit_tests;

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use crate::local_files::{clean_name, is_blob_id};

pub use parcel::{Contents, DropProblem, Parcel, Parcels, Stage, file_to_send};

pub const DROP: &str = "drop:";
pub const TAKES_DROPS: &str = "drop";
pub const MAX_TEXT_BYTES: usize = 64 * 1024;
pub const MAX_FILE_BYTES: u64 = 100_000_000;
pub const PART_BYTES: u64 = 1855 * 1024 - 4;
pub const KEPT_MS: i64 = 7 * 86_400_000;
pub const MOST_DEVICES: usize = 64;
const LONG_TEXT_NAME: &str = "Text.txt";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DropFile {
    pub name: String,
    pub size: u64,
    pub sha256: String,
    pub blob: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dropped {
    Text(String),
    File { file: DropFile, keys: Vec<String> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DropRecord {
    pub to: String,
    pub from: String,
    pub at: i64,
    pub what: Dropped,
}

#[must_use]
pub fn parts_of(size: u64) -> u64 {
    size.div_ceil(PART_BYTES).max(1)
}

#[must_use]
pub fn part_size(size: u64, part: u64) -> u64 {
    size.saturating_sub(part.saturating_mul(PART_BYTES))
        .min(PART_BYTES)
}

pub(crate) fn is_uuid(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(at, byte)| {
            if matches!(at, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                matches!(byte, b'0'..=b'9' | b'a'..=b'f')
            }
        })
}

#[must_use]
pub fn is_drop_key(key: &str) -> bool {
    key.strip_prefix(DROP).is_some_and(is_uuid)
}

#[must_use]
pub fn as_a_file(text: &str) -> Option<&'static str> {
    (text.len() > MAX_TEXT_BYTES).then_some(LONG_TEXT_NAME)
}

fn text_in<'a>(fields: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    fields.get(key)?.as_str()
}

fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl DropFile {
    #[must_use]
    pub fn from_value(value: &Value) -> Option<Self> {
        let fields = value.as_object()?;
        let file = Self {
            name: text_in(fields, "n")?.to_owned(),
            size: fields.get("s")?.as_u64()?,
            sha256: text_in(fields, "h")?.to_owned(),
            blob: text_in(fields, "b")?.to_owned(),
        };
        (clean_name(&file.name) == file.name
            && file.size <= MAX_FILE_BYTES
            && is_sha256(&file.sha256)
            && is_blob_id(&file.blob))
        .then_some(file)
    }

    #[must_use]
    pub fn to_value(&self) -> Value {
        json!({ "n": self.name, "s": self.size, "h": self.sha256, "b": self.blob })
    }

    #[must_use]
    pub fn parts(&self) -> u64 {
        parts_of(self.size)
    }
}

fn keys_in(value: &Value) -> Option<Vec<String>> {
    let keys: Vec<String> = value
        .as_array()?
        .iter()
        .map(|key| {
            key.as_str()
                .filter(|key| is_drop_key(key))
                .map(str::to_owned)
        })
        .collect::<Option<_>>()?;
    let different: BTreeSet<_> = keys.iter().collect();
    ((1..=MOST_DEVICES).contains(&keys.len()) && different.len() == keys.len()).then_some(keys)
}

impl DropRecord {
    #[must_use]
    pub fn from_value(key: &str, value: &Value) -> Option<Self> {
        let fields = value.as_object()?;
        let what = match (fields.get("x"), fields.get("f")) {
            (Some(text), None) => {
                let text = text.as_str()?;
                (!text.is_empty() && text.len() <= MAX_TEXT_BYTES)
                    .then(|| Dropped::Text(text.to_owned()))?
            }
            (None, Some(file)) => {
                let keys = keys_in(fields.get("k")?)?;
                let file = DropFile::from_value(file)?;
                keys.iter()
                    .any(|one| one == key)
                    .then_some(Dropped::File { file, keys })?
            }
            _ => return None,
        };
        let device = |name: &str| text_in(fields, name).filter(|id| !id.is_empty());
        (is_drop_key(key)).then_some(Self {
            to: device("to")?.to_owned(),
            from: device("from")?.to_owned(),
            at: fields.get("at")?.as_i64()?,
            what,
        })
    }

    #[must_use]
    pub fn to_value(&self) -> Value {
        let mut value = json!({ "to": self.to, "from": self.from, "at": self.at });
        if let Some(fields) = value.as_object_mut() {
            match &self.what {
                Dropped::Text(text) => {
                    fields.insert("x".into(), json!(text));
                }
                Dropped::File { file, keys } => {
                    fields.insert("f".into(), file.to_value());
                    fields.insert("k".into(), json!(keys));
                }
            }
        }
        value
    }

    #[must_use]
    pub fn is_over(&self, now: i64) -> bool {
        now.saturating_sub(self.at) >= KEPT_MS
    }
}

const TAKEN_BY_WINDOWS: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];

fn is_a_device_on_windows(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let numbered = stem
        .get(..3)
        .filter(|start| start.eq_ignore_ascii_case("COM") || start.eq_ignore_ascii_case("LPT"))
        .and_then(|_| stem.get(3..))
        .is_some_and(|rest| rest.len() == 1 && rest.bytes().all(|b| b.is_ascii_digit()));
    numbered
        || TAKEN_BY_WINDOWS
            .iter()
            .any(|taken| stem.eq_ignore_ascii_case(taken))
}

#[must_use]
pub fn name_on_disk(name: &str, copy: usize) -> String {
    let name = clean_name(name);
    let name = name.trim_end_matches(['.', ' ']);
    let name = match name {
        "" => "File".to_owned(),
        name if is_a_device_on_windows(name) => format!("_{name}"),
        name => name.to_owned(),
    };
    if copy == 0 {
        return name;
    }
    match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => format!("{stem} ({copy}).{extension}"),
        _ => format!("{name} ({copy})"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn key(n: u8) -> String {
        format!("{DROP}0000000{n}-0000-4000-8000-000000000000")
    }

    fn file() -> DropFile {
        DropFile {
            name: "Trip to Oslo.pdf".into(),
            size: PART_BYTES * 3 + 1,
            sha256: "0a".repeat(32),
            blob: "a".repeat(26),
        }
    }

    fn record(what: Dropped) -> DropRecord {
        DropRecord {
            to: "B".into(),
            from: "A".into(),
            at: 1_700_000_000_000,
            what,
        }
    }

    #[test]
    fn a_record_reads_back_as_it_was_written() {
        let text = record(Dropped::Text("hello\nÅse".into()));
        assert_eq!(
            DropRecord::from_value(&key(1), &text.to_value()),
            Some(text)
        );
        let keys = vec![key(1), key(2)];
        let sent = record(Dropped::File { file: file(), keys });
        assert_eq!(
            DropRecord::from_value(&key(2), &sent.to_value()),
            Some(sent.clone())
        );
        assert_eq!(DropRecord::from_value(&key(3), &sent.to_value()), None);
    }

    #[test]
    fn a_record_that_breaks_any_rule_is_refused() {
        let keys = vec![key(1)];
        let whole = record(Dropped::File { file: file(), keys }).to_value();
        let is_read = |value: &Value| DropRecord::from_value(&key(1), value).is_some();
        assert!(is_read(&whole));
        let changed = |path: &str, to: Value| {
            let mut value = whole.clone();
            *value.pointer_mut(path).unwrap() = to;
            value
        };
        for (path, to) in [
            ("/to", json!("")),
            ("/from", json!(7)),
            ("/at", json!("now")),
            ("/f/n", json!("../../.zshrc")),
            ("/f/n", json!(".hidden")),
            ("/f/n", json!("a\u{202e}fdp.exe")),
            ("/f/s", json!(MAX_FILE_BYTES + 1)),
            ("/f/s", json!(-1)),
            ("/f/h", json!("0A".repeat(32))),
            ("/f/h", json!("0a")),
            ("/f/b", json!("../../../../../../../../../")),
            ("/k", json!([])),
            ("/k", json!([key(1), key(1)])),
            ("/k", json!([key(1), "send:1"])),
            ("/k", json!([key(2)])),
        ] {
            assert!(!is_read(&changed(path, to.clone())), "{path} {to}");
        }
        for missing in ["to", "from", "at", "f", "k"] {
            let mut value = whole.clone();
            value.as_object_mut().unwrap().remove(missing);
            assert!(!is_read(&value), "without {missing}");
        }
        let mut both = whole.clone();
        both.as_object_mut()
            .unwrap()
            .insert("x".into(), json!("text"));
        assert!(!is_read(&both));
        let text = |text: &str| record(Dropped::Text(text.into())).to_value();
        assert!(is_read(&text(&"x".repeat(MAX_TEXT_BYTES))));
        assert!(!is_read(&text(&"x".repeat(MAX_TEXT_BYTES + 1))));
        assert!(!is_read(&text("")));
        for value in [Value::Null, json!([]), json!("x"), json!({})] {
            assert!(!is_read(&value), "{value}");
        }
    }

    #[test]
    fn the_parts_cover_a_file_exactly_and_the_largest_fits() {
        for size in [
            0,
            1,
            PART_BYTES - 1,
            PART_BYTES,
            PART_BYTES + 1,
            MAX_FILE_BYTES,
        ] {
            let parts = parts_of(size);
            assert!((1..=64).contains(&parts));
            let covered: u64 = (0..parts).map(|n| part_size(size, n)).sum();
            assert_eq!(covered, size);
            assert_eq!(part_size(size, parts), 0);
        }
        assert_eq!(parts_of(MAX_FILE_BYTES), 53);
    }

    #[test]
    fn a_name_is_safe_on_every_system_and_a_copy_keeps_its_kind() {
        let name = |name: &str| name_on_disk(name, 0);
        assert_eq!(name("Report.pdf"), "Report.pdf");
        assert_eq!(name("../../.zshrc"), "zshrc");
        assert_eq!(name("con"), "_con");
        assert_eq!(name("NUL.txt"), "_NUL.txt");
        assert_eq!(name("lpt1.tar.gz"), "_lpt1.tar.gz");
        assert_eq!(name("Computer.txt"), "Computer.txt");
        assert_eq!(name("COM10"), "COM10");
        assert_eq!(name("notes..."), "notes");
        assert_eq!(name("..."), "File");
        assert_eq!(name_on_disk("Report.pdf", 2), "Report (2).pdf");
        assert_eq!(name_on_disk("Makefile", 1), "Makefile (1)");
        let parts = ["a", "é", ".", " ", "\\", "/", "con", "\u{202e}", ":", "\n"];
        for a in parts {
            for b in parts {
                for c in parts {
                    for copy in [0, 1] {
                        let made = name_on_disk(&format!("{a}{b}{c}"), copy);
                        assert!(!made.is_empty() && !made.starts_with('.'), "{made:?}");
                        assert!(!made.ends_with(['.', ' ']), "{made:?}");
                        assert!(!made.contains(['/', '\\', ':', '\n']), "{made:?}");
                        assert!(!is_a_device_on_windows(&made), "{made:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_drop_is_over_after_seven_days_whatever_the_clocks_say() {
        let drop = record(Dropped::Text("x".into()));
        assert!(!drop.is_over(drop.at - 1_000_000));
        assert!(!drop.is_over(drop.at + KEPT_MS - 1));
        assert!(drop.is_over(drop.at + KEPT_MS));
        let odd = DropRecord {
            at: i64::MIN,
            ..drop
        };
        assert!(odd.is_over(i64::MAX) && odd.is_over(0));
    }
}
