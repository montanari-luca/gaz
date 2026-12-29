use super::*;

const NOW: i64 = 1_700_000_000_000;
const MINUTE: i64 = 60_000;

type Device = (&'static str, Option<i64>, Option<&'static str>);

fn offered(devices: &[Device], used_here_at: Option<i64>) -> Option<&'static str> {
    used_last(
        devices,
        |device| LastUse {
            device_id: device.0,
            used_at: device.1,
            first_page: device.2,
        },
        NOW,
        |_| used_here_at,
    )
    .map(|device| device.0)
}

#[test]
fn only_the_device_used_last_and_lately_is_offered_in_every_order() {
    let ages = [
        None,
        Some(-3),
        Some(-2),
        Some(0),
        Some(7),
        Some(15),
        Some(16),
    ];
    let pages = [None, Some("https://a.example/"), Some("ardia://settings")];
    for first in ages {
        for second in ages {
            for page in pages {
                let used = |age: Option<i64>| age.map(|age| NOW - age * MINUTE);
                let counts = |age: &i64| (-2..=15).contains(age);
                let one = ("one", used(first), page);
                let two = ("two", used(second), Some("https://b.example/"));
                let last = match (first.filter(counts), second.filter(counts)) {
                    (Some(a), Some(b)) if a < b => Some("one"),
                    (Some(_), None) => Some("one"),
                    (_, Some(_)) => Some("two"),
                    (None, None) => None,
                };
                let opens = page == Some("https://a.example/");
                let expected = last.filter(|id| *id == "two" || opens);
                assert_eq!(offered(&[one, two], None), expected, "{first:?} {second:?}");
                assert_eq!(offered(&[two, one], None), expected, "{first:?} {second:?}");
            }
        }
    }
}

#[test]
fn a_page_used_here_since_is_never_offered() {
    let used = NOW - 5 * MINUTE;
    let devices = [("one", Some(used), Some("https://a.example/"))];
    assert_eq!(offered(&devices, Some(used - 1)), Some("one"));
    assert_eq!(offered(&devices, Some(used)), None);
    assert_eq!(offered(&devices, Some(NOW)), None);
}
