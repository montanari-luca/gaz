use super::*;
use serde_json::json;

const SECOND: Millis = 1_000;
const START: Millis = 1_700_000_040_000;

fn list(page: &str) -> Value {
    json!({ "n": "Studio", "tabs": [{ "u": page, "t": "A page" }] })
}

#[test]
fn a_day_in_front_of_one_page_writes_at_most_twelve_times_an_hour() {
    for cycle in [15, 60] {
        let mut told: Option<Value> = None;
        let mut writes = 0;
        let mut now = START;
        while now < START + 24 * 60 * MINUTE_MS {
            let mut next = list("https://long.example/");
            tell_use(&mut next, told.as_ref(), Some(now));
            let at = used_at(&next).expect("a time");
            assert!((0..USE_REST_MS + MINUTE_MS).contains(&(now - at)), "{at}");
            if told.as_ref() != Some(&next) {
                writes += 1;
                told = Some(next);
            }
            now += cycle * SECOND;
        }
        assert!((280..=288).contains(&writes), "{writes} at {cycle} s");
    }
}

#[test]
fn a_changed_list_carries_the_newest_time_and_an_unused_device_writes_nothing() {
    let mut told = list("https://a.example/");
    tell_use(&mut told, None, Some(START));
    let mut other = list("https://b.example/");
    tell_use(&mut other, Some(&told), Some(START + MINUTE_MS));
    assert_eq!(used_at(&other), Some(START + MINUTE_MS));
    for hours in 0..48 {
        let mut same = list("https://b.example/");
        tell_use(&mut same, Some(&other), Some(START + MINUTE_MS));
        assert_eq!(same, other, "{hours} hours later");
    }
}

#[test]
fn switching_it_off_takes_the_time_out_and_a_clock_set_back_is_followed() {
    let mut told = list("https://a.example/");
    tell_use(&mut told, None, Some(START));
    let mut off = told.clone();
    tell_use(&mut off, Some(&told), None);
    assert_eq!(off, list("https://a.example/"));
    let mut back = list("https://a.example/");
    tell_use(&mut back, Some(&told), Some(START - 60 * MINUTE_MS));
    assert_eq!(used_at(&back), Some(START - 60 * MINUTE_MS));
}
