use serde_json::{Map, Value};

pub const PLACE: &str = "pl";
pub const MAX_LINE: usize = 120;
const MAX_PIXELS: i64 = 100_000_000;
const MAX_SECONDS: i64 = 1_000_000;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Place {
    pub scrolled: i64,
    pub room: i64,
    pub line: String,
    pub seconds: i64,
}

fn whole(value: Option<&Value>, most: i64) -> i64 {
    #[allow(clippy::cast_possible_truncation)]
    value
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite())
        .map_or(0, |n| n as i64)
        .clamp(0, most)
}

fn short(line: &str) -> String {
    let mut units = 0;
    line.chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= MAX_LINE
        })
        .collect()
}

impl Place {
    #[must_use]
    pub fn from_value(value: Option<&Value>) -> Option<Place> {
        let fields = value?.as_object()?;
        let room = whole(fields.get("h"), MAX_PIXELS);
        let place = Place {
            scrolled: whole(fields.get("y"), MAX_PIXELS).min(room),
            room,
            line: fields
                .get("s")
                .and_then(Value::as_str)
                .map_or_else(String::new, short),
            seconds: whole(fields.get("m"), MAX_SECONDS),
        };
        (place.scrolled > 0 || place.seconds > 0).then_some(place)
    }

    #[must_use]
    pub fn to_value(&self) -> Value {
        let mut fields = Map::new();
        if self.scrolled > 0 {
            fields.insert("y".into(), self.scrolled.into());
            fields.insert("h".into(), self.room.into());
            if !self.line.is_empty() {
                fields.insert("s".into(), short(&self.line).into());
            }
        }
        if self.seconds > 0 {
            fields.insert("m".into(), self.seconds.into());
        }
        Value::Object(fields)
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_place_survives_its_record_and_an_empty_one_is_none() {
        let place = Place {
            scrolled: 640,
            room: 5_000,
            line: "It was the best of times".into(),
            seconds: 95,
        };
        assert_eq!(Place::from_value(Some(&place.to_value())), Some(place));
        let video = json!({ "m": 95 });
        let read = Place::from_value(Some(&video)).expect("a media time alone");
        assert_eq!((read.scrolled, read.seconds), (0, 95));
        assert_eq!(read.to_value(), video);
        for nothing in [
            json!({}),
            json!({ "y": 0, "h": 900, "s": "top" }),
            json!(null),
        ] {
            assert_eq!(Place::from_value(Some(&nothing)), None, "{nothing}");
        }
        assert_eq!(Place::from_value(None), None);
    }

    #[test]
    fn what_another_device_wrote_is_bounded_before_use() {
        let hostile = json!({ "y": 1e300, "h": -5, "s": 7, "m": "1" });
        assert_eq!(Place::from_value(Some(&hostile)), None);
        let long = json!({ "y": 1e300, "h": 1e300, "s": "🦀".repeat(500), "m": -1 });
        let read = Place::from_value(Some(&long)).expect("a place");
        assert_eq!((read.scrolled, read.room), (MAX_PIXELS, MAX_PIXELS));
        assert_eq!(read.line.encode_utf16().count(), MAX_LINE);
        assert_eq!(read.seconds, 0);
        for odd in [
            json!([1]),
            json!("y"),
            json!({ "y": [], "h": {}, "m": true }),
        ] {
            assert_eq!(Place::from_value(Some(&odd)), None, "{odd}");
        }
    }
}
