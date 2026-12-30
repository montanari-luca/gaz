use crate::url::{InputKind, classify};

const EVERYWHERE: [&str; 4] = [
    "all devices",
    "all my devices",
    "my devices",
    "every device",
];
const HERE: [&str; 4] = ["this mac", "this computer", "this pc", "this device"];
const WEEKDAYS: [&str; 7] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Day {
    Soonest,
    Today,
    Tomorrow,
    Weekday(i64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Where {
    Everywhere,
    Here,
    Named(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sentence {
    pub url: String,
    pub on: Where,
    pub day: Day,
    pub minute: i64,
}

fn number(text: &str) -> Option<i64> {
    ((1..=2).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

pub fn clock_time(text: &str) -> Option<i64> {
    let lower = text.trim().to_ascii_lowercase();
    let half = [("am", 0), ("pm", 12)]
        .into_iter()
        .find_map(|(end, hours)| Some((lower.strip_suffix(end)?.trim_end(), hours)));
    let (clock, minutes) = match half
        .map_or(lower.as_str(), |(clock, _)| clock)
        .split_once(':')
    {
        Some((hour, minute)) => (hour, Some(minute)),
        None => (half?.0, None),
    };
    let hour = number(clock)?;
    let minute = match minutes {
        Some(minute) if minute.len() == 2 => number(minute).filter(|minute| *minute < 60)?,
        Some(_) => return None,
        None => 0,
    };
    let hour = match half {
        Some((_, later)) => (1..=12).contains(&hour).then_some(hour % 12 + later)?,
        None => Some(hour).filter(|hour| *hour < 24)?,
    };
    Some(hour * 60 + minute)
}

fn day_called(word: &str) -> Option<Day> {
    match word {
        "today" => Some(Day::Today),
        "tomorrow" => Some(Day::Tomorrow),
        _ => {
            let at = WEEKDAYS.iter().position(|day| *day == word)?;
            Some(Day::Weekday(at as i64))
        }
    }
}

fn ending_in_a_day<'a>(words: &'a [&'a str]) -> (&'a [&'a str], Option<Day>) {
    let Some((last, rest)) = words.split_last() else {
        return (words, None);
    };
    match day_called(&last.to_lowercase()) {
        Some(day @ Day::Weekday(_)) => match rest.split_last() {
            Some((on, before)) if on.eq_ignore_ascii_case("on") => (before, Some(day)),
            _ => (rest, Some(day)),
        },
        Some(day) => (rest, Some(day)),
        None => (words, None),
    }
}

pub fn sentence(typed: &str) -> Option<Sentence> {
    let words: Vec<&str> = typed.split_whitespace().collect();
    let [open, address, on, rest @ ..] = words.as_slice() else {
        return None;
    };
    if !open.eq_ignore_ascii_case("open") || !on.eq_ignore_ascii_case("on") {
        return None;
    }
    let InputKind::Url(url) = classify(address) else {
        return None;
    };
    let at = rest
        .iter()
        .rposition(|word| word.eq_ignore_ascii_case("at"))?;
    let (before, from_at) = rest.split_at_checked(at)?;
    let (_, after) = from_at.split_first()?;
    let (clock, day_after) = ending_in_a_day(after);
    let (name, day_before) = ending_in_a_day(before);
    if name.is_empty() || (day_after.is_some() && day_before.is_some()) {
        return None;
    }
    let name = name.join(" ");
    let lower = name.to_lowercase();
    Some(Sentence {
        url,
        on: if EVERYWHERE.contains(&lower.as_str()) {
            Where::Everywhere
        } else if HERE.contains(&lower.as_str()) {
            Where::Here
        } else {
            Where::Named(name)
        },
        day: day_before.or(day_after).unwrap_or(Day::Soonest),
        minute: clock_time(&clock.join(" "))?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(typed: &str) -> Option<(String, Where, Day, i64)> {
        sentence(typed).map(|s| (s.url, s.on, s.day, s.minute))
    }

    #[test]
    fn a_complete_sentence_is_read() {
        let site = || "https://website.com".to_owned();
        let named = |name: &str| Where::Named(name.into());
        for (typed, on, day, minute) in [
            (
                "open website.com on all devices tomorrow at 6am",
                Where::Everywhere,
                Day::Tomorrow,
                360,
            ),
            (
                "Open website.com on All Devices at 6:30 PM",
                Where::Everywhere,
                Day::Soonest,
                1110,
            ),
            (
                "open website.com on my devices at 18:00 today",
                Where::Everywhere,
                Day::Today,
                1080,
            ),
            (
                "open  https://website.com  on this mac on monday at 12am",
                Where::Here,
                Day::Weekday(0),
                0,
            ),
            (
                "open website.com on Luca’s iPad Sunday at 12:05pm",
                named("Luca’s iPad"),
                Day::Weekday(6),
                725,
            ),
            (
                "open website.com on Mac at Work tomorrow at 00:07",
                named("Mac at Work"),
                Day::Tomorrow,
                7,
            ),
        ] {
            assert_eq!(read(typed), Some((site(), on, day, minute)), "{typed}");
        }
    }

    #[test]
    fn anything_short_of_a_complete_sentence_is_not() {
        let whole = "open website.com on all devices tomorrow at 6am";
        for end in whole.char_indices().map(|(at, _)| at) {
            assert_eq!(read(&whole[..end]), None, "{}", &whole[..end]);
        }
        for typed in [
            "open website.com on all devices tomorrow at 6",
            "open website.com on all devices tomorrow at 6 am please",
            "open website.com on all devices tomorrow at 13pm",
            "open website.com on all devices tomorrow at 0am",
            "open website.com on all devices tomorrow at 24:00",
            "open website.com on all devices tomorrow at 6:5",
            "open website.com on all devices tomorrow at 6:60",
            "open website.com on all devices tomorrow at 6am tomorrow",
            "open website.com on all devices tomorrow",
            "open website.com tomorrow at 6am",
            "open website.com on tomorrow at 6am",
            "open website.com at 6am on all devices",
            "open the store on main street tomorrow at 6am",
            "open website on all devices tomorrow at 6am",
            "how to open website.com on all devices tomorrow at 6am",
            "website.com on all devices tomorrow at 6am",
            "? open website.com on all devices tomorrow at 6am",
            "",
            "open",
        ] {
            assert_eq!(read(typed), None, "{typed}");
        }
    }

    #[test]
    fn every_minute_of_the_day_reads_in_both_clocks() {
        for minute in 0..24 * 60 {
            let (hour, past) = (minute / 60, minute % 60);
            assert_eq!(clock_time(&format!("{hour}:{past:02}")), Some(minute));
            let half = if hour < 12 { "am" } else { "PM" };
            let twelve = (hour + 11) % 12 + 1;
            assert_eq!(
                clock_time(&format!("{twelve}:{past:02} {half}")),
                Some(minute)
            );
        }
        for bad in ["", "am", ":30", "6", "6:", "+6am", "006am", "6:300", "６am"] {
            assert_eq!(clock_time(bad), None, "{bad}");
        }
    }
}
