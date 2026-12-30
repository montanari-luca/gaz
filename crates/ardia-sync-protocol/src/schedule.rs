use std::collections::HashSet;
use std::fmt;
use std::hash::BuildHasher;

use ardia_sync_merge::{ExtractContext, IndexMap};
use serde_json::{Map, Value};

use crate::tabs::{MAX_SENT_TITLE, sendable_url};

pub const SCHEDULE: &str = "sched:";
pub const OPENS_SCHEDULES: &str = "sched";
pub const DAY: i64 = 24 * 60;
pub const LATE: i64 = DAY;
pub const ANSWERS_KEPT: i64 = 90 * DAY;
pub const OWN_KEPT: i64 = 8 * DAY;
pub const OTHERS_KEPT: i64 = 30 * DAY;
pub const MOST_LISTED: usize = 500;
const MAX_DEVICES: usize = 64;
const MAX_ID: usize = 128;
const YEARS: std::ops::RangeInclusive<i64> = 1970..=9999;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WallTime(i64);

fn day_number(year: i64, month: i64, day: i64) -> i64 {
    let shifted = if month > 2 { year } else { year - 1 };
    let era = shifted.div_euclid(400);
    let of_era = shifted.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

fn date_of(day: i64) -> (i64, i64, i64) {
    let days = day + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let years = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * years + years / 4 - years / 100);
    let shifted = (5 * of_year + 2) / 153;
    let month = (shifted + 2) % 12 + 1;
    let year = years + era * 400 + i64::from(month <= 2);
    (year, month, of_year - (153 * shifted + 2) / 5 + 1)
}

fn digits(text: &str, count: usize) -> Option<i64> {
    (text.len() == count && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

impl WallTime {
    #[must_use]
    pub fn at(unix_ms: i64, utc_offset_seconds: i32) -> WallTime {
        let local = unix_ms.saturating_add(i64::from(utc_offset_seconds) * 1000);
        WallTime(local.div_euclid(60_000))
    }

    #[must_use]
    pub fn on(day: i64, minute: i64) -> WallTime {
        WallTime(day * DAY + minute)
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<WallTime> {
        let (date, time) = text.split_once('T')?;
        let mut parts = date.splitn(3, '-');
        let year = digits(parts.next()?, 4).filter(|year| YEARS.contains(year))?;
        let month = digits(parts.next()?, 2)?;
        let day = digits(parts.next()?, 2)?;
        let (hour, minute) = time.split_once(':')?;
        let hour = digits(hour, 2).filter(|hour| *hour < 24)?;
        let minute = digits(minute, 2).filter(|minute| *minute < 60)?;
        let number = (1..=12)
            .contains(&month)
            .then(|| day_number(year, month, day))?;
        (date_of(number) == (year, month, day)).then(|| WallTime::on(number, hour * 60 + minute))
    }

    #[must_use]
    pub fn day(self) -> i64 {
        self.0.div_euclid(DAY)
    }

    #[must_use]
    pub fn minute(self) -> i64 {
        self.0.rem_euclid(DAY)
    }

    #[must_use]
    pub fn weekday(self) -> i64 {
        (self.day() + 3).rem_euclid(7)
    }

    #[must_use]
    pub fn date(self) -> (i64, i64, i64) {
        date_of(self.day())
    }

    #[must_use]
    pub fn since(self, earlier: WallTime) -> i64 {
        self.0 - earlier.0
    }
}

impl fmt::Display for WallTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (year, month, day) = self.date();
        let (hour, minute) = (self.minute() / 60, self.minute() % 60);
        write!(f, "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Waits(i64),
    Opens,
    Over,
}

#[must_use]
pub fn turn(
    opens: WallTime,
    now: WallTime,
    answered: Option<WallTime>,
    joined: Option<WallTime>,
) -> Turn {
    if answered.is_some_and(|answered| answered >= opens)
        || joined.is_some_and(|joined| joined > opens)
    {
        return Turn::Over;
    }
    match now.since(opens) {
        early if early < 0 => Turn::Waits(-early),
        late if late < LATE => Turn::Opens,
        _ => Turn::Over,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scheduled {
    pub url: String,
    pub title: String,
    pub opens: WallTime,
    pub to: Option<Vec<String>>,
    pub from: String,
    pub made_at: i64,
}

fn short(text: &str, most: usize) -> String {
    let mut units = 0;
    text.chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= most
        })
        .collect()
}

fn is_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_ID
}

impl Scheduled {
    #[must_use]
    pub fn from_value(value: &Value) -> Option<Scheduled> {
        let fields = value.as_object()?;
        let text = |key: &str| fields.get(key).and_then(Value::as_str);
        let to = match fields.get("to") {
            None => None,
            Some(devices) => {
                let devices: Vec<String> = devices
                    .as_array()?
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|id| is_id(id))
                    .take(MAX_DEVICES)
                    .map(str::to_owned)
                    .collect();
                Some(devices).filter(|devices| !devices.is_empty())?.into()
            }
        };
        #[allow(clippy::cast_possible_truncation)]
        let made_at = fields
            .get("at")
            .and_then(Value::as_f64)
            .filter(|at| at.is_finite())
            .map_or(0, |at| at as i64);
        Some(Scheduled {
            url: text("u").filter(|url| sendable_url(url))?.to_owned(),
            title: short(text("t").unwrap_or_default(), MAX_SENT_TITLE),
            opens: WallTime::parse(text("w")?)?,
            to,
            from: text("from")
                .filter(|id| is_id(id))
                .unwrap_or_default()
                .to_owned(),
            made_at,
        })
    }

    #[must_use]
    pub fn to_value(&self) -> Value {
        let mut fields = Map::new();
        fields.insert("u".into(), self.url.clone().into());
        fields.insert("t".into(), short(&self.title, MAX_SENT_TITLE).into());
        fields.insert("w".into(), self.opens.to_string().into());
        if let Some(to) = &self.to {
            fields.insert("to".into(), to.clone().into());
        }
        fields.insert("from".into(), self.from.clone().into());
        fields.insert("at".into(), self.made_at.into());
        Value::Object(fields)
    }

    #[must_use]
    pub fn is_for(&self, device: &str) -> bool {
        self.to
            .as_ref()
            .is_none_or(|to| to.iter().any(|id| id == device))
    }
}

pub type Edits = Map<String, Value>;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Telling {
    pub values: IndexMap<String, Value>,
    pub deleted: HashSet<String>,
}

fn is_past_keeping(record: Option<&Value>, device: &str, now: WallTime) -> bool {
    record.and_then(Scheduled::from_value).is_some_and(|page| {
        let kept = if page.from == device {
            OWN_KEPT
        } else {
            OTHERS_KEPT
        };
        now.since(page.opens) > kept
    })
}

pub fn to_tell(edits: &mut Edits, device: &str, cx: &ExtractContext) -> Telling {
    edits.retain(|key, edit| {
        let told = cx.base(key).unwrap_or(Value::Null);
        cx.queued(key) || told != *edit
    });
    let now = WallTime::at(cx.now, 0);
    let mut telling = Telling::default();
    for key in cx.base_keys(SCHEDULE) {
        if !edits.contains_key(&key) && is_past_keeping(cx.base(&key).as_ref(), device, now) {
            telling.deleted.insert(key);
        }
    }
    for (key, edit) in &*edits {
        if edit.is_null() {
            telling.deleted.insert(key.clone());
        } else {
            telling.values.insert(key.clone(), edit.clone());
        }
    }
    telling
}

pub fn forget_told<S: BuildHasher>(waiting: &mut Edits, sent: &Edits, keys: &HashSet<String, S>) {
    waiting.retain(|key, edit| !keys.contains(key) || sent.get(key.as_str()) != Some(edit));
}

pub fn listed(
    records: impl IntoIterator<Item = (String, Value)>,
    edits: Edits,
) -> Vec<(String, Scheduled)> {
    let mut all: IndexMap<String, Value> = records.into_iter().collect();
    all.extend(edits);
    let mut pages: Vec<(String, Scheduled)> = all
        .into_iter()
        .filter_map(|(key, value)| Some((key, Scheduled::from_value(&value)?)))
        .collect();
    pages.sort_by(|a, b| (b.1.opens, &b.0).cmp(&(a.1.opens, &a.0)));
    pages.truncate(MOST_LISTED);
    pages.reverse();
    pages
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    fn with(record: &Value, field: &str, value: Value) -> Value {
        let mut fields = record.as_object().unwrap().clone();
        fields.insert(field.to_owned(), value);
        Value::Object(fields)
    }

    fn wall(text: &str) -> WallTime {
        WallTime::parse(text).unwrap()
    }

    #[test]
    fn every_day_for_four_centuries_reads_back_as_written() {
        let (mut year, mut month, mut day) = (1970, 1, 1);
        for number in 0..146_097 {
            let at = WallTime::on(number, number % DAY);
            assert_eq!(at.date(), (year, month, day));
            assert_eq!(wall(&at.to_string()), at);
            assert_eq!(at.weekday(), (number + 3) % 7);
            let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
            let length = match month {
                2 => 28 + i64::from(leap),
                4 | 6 | 9 | 11 => 30,
                _ => 31,
            };
            day += 1;
            if day > length {
                (day, month) = (1, month + 1);
            }
            if month > 12 {
                (month, year) = (1, year + 1);
            }
        }
        assert_eq!(wall("2026-12-28T00:00").weekday(), 0);
    }

    #[test]
    fn only_a_real_date_and_time_is_read() {
        for bad in [
            "",
            "2026-12-29",
            "2026-02-29T06:00",
            "2026-13-01T06:00",
            "2026-00-10T06:00",
            "2026-12-00T06:00",
            "2026-12-29T24:00",
            "2026-12-29T06:60",
            "2026-12-29T6:00",
            "2026-12-29T06:00:00",
            "2026-12-29T06:00Z",
            "2026-12-29 06:00",
            "1969-12-31T06:00",
            "+026-12-29T06:00",
            "2026-1２-29T06:00",
        ] {
            assert_eq!(WallTime::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_clock_is_read_in_its_own_time_zone() {
        let at = 1_798_520_399_000;
        assert_eq!(WallTime::at(at, 0).to_string(), "2026-12-29T04:59");
        assert_eq!(WallTime::at(at, 3600).to_string(), "2026-12-29T05:59");
        assert_eq!(WallTime::at(at, -36_000).to_string(), "2026-12-28T18:59");
        assert_eq!(
            WallTime::at(at + 1000, 3600).to_string(),
            "2026-12-29T06:00"
        );
    }

    #[test]
    fn a_page_opens_from_its_time_until_the_same_time_a_day_later() {
        let opens = wall("2026-12-29T06:00");
        let at = |now: &str| turn(opens, wall(now), None, None);
        assert_eq!(at("2026-12-29T05:58"), Turn::Waits(2));
        assert_eq!(at("2026-12-29T06:00"), Turn::Opens);
        assert_eq!(at("2026-12-30T05:59"), Turn::Opens);
        assert_eq!(at("2026-12-30T06:00"), Turn::Over);
        let now = wall("2026-12-29T07:00");
        assert_eq!(turn(opens, now, Some(opens), None), Turn::Over);
        assert_eq!(
            turn(opens, now, Some(wall("2026-12-29T05:59")), None),
            Turn::Opens
        );
        assert_eq!(
            turn(opens, now, None, Some(wall("2026-12-29T06:30"))),
            Turn::Over
        );
        assert_eq!(turn(opens, now, None, Some(opens)), Turn::Opens);
    }

    #[test]
    fn a_record_reads_back_and_a_broken_one_is_refused() {
        let page = Scheduled {
            url: "https://example.com/".into(),
            title: "Example".into(),
            opens: wall("2026-12-29T06:00"),
            to: None,
            from: "mac".into(),
            made_at: 5,
        };
        let whole = json!({
            "u": "https://example.com/", "t": "Example", "w": "2026-12-29T06:00",
            "from": "mac", "at": 5
        });
        assert_eq!(page.to_value(), whole);
        assert_eq!(Scheduled::from_value(&whole), Some(page.clone()));
        assert!(page.is_for("anyone"));
        let some = Scheduled {
            to: Some(vec!["mac".into()]),
            ..page
        };
        assert_eq!(Scheduled::from_value(&some.to_value()), Some(some.clone()));
        assert!(some.is_for("mac") && !some.is_for("phone"));
        for (field, bad) in [
            ("u", json!("javascript:alert(1)")),
            ("u", json!("file:///etc/passwd")),
            ("u", json!(null)),
            ("w", json!("tomorrow")),
            ("w", json!(5)),
            ("to", json!([])),
            ("to", json!("mac")),
            ("to", json!(null)),
        ] {
            let broken = with(&whole, field, bad);
            assert_eq!(Scheduled::from_value(&broken), None, "{broken}");
        }
        let long = with(&whole, "t", json!("é".repeat(9000)));
        let long = with(&long, "at", json!("soon"));
        let long = Scheduled::from_value(&long).unwrap();
        assert_eq!((long.title.chars().count(), long.made_at), (500, 0));
    }
}
