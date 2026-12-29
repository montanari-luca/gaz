use super::*;
use serde_json::json;

const NOW: Millis = 1_700_000_000_000;

fn tab(page: &str, used: Option<Millis>) -> LocalTab {
    LocalTab {
        u: page.into(),
        t: String::new(),
        at: 0.0,
        p: None,
        used,
    }
}

fn first(
    uses: [Option<Millis>; 3],
    told: Option<(usize, Millis)>,
) -> (Vec<String>, Option<Millis>) {
    let tabs: Vec<LocalTab> = ["0", "1", "2"]
        .iter()
        .zip(uses)
        .map(|(p, at)| tab(p, at))
        .collect();
    let mut recent: Vec<&LocalTab> = tabs.iter().collect();
    let told = told.map(|(page, at)| json!({ "tabs": [{ "u": page.to_string() }], "a": at }));
    let used = put_used_first(&mut recent, told.as_ref(), NOW);
    (recent.iter().map(|tab| tab.u.clone()).collect(), used)
}

#[test]
fn the_tab_used_last_comes_first_and_the_others_keep_their_order() {
    let times = [None, Some(NOW - 9), Some(NOW - 4), Some(NOW), Some(NOW + 1)];
    let past = |at: Option<Millis>| at.filter(|at| *at <= NOW);
    for a in times {
        for b in times {
            for c in times {
                let (order, used) = first([a, b, c], None);
                let known = [a, b, c].map(past);
                let newest = known.into_iter().flatten().max();
                assert_eq!(used, newest);
                let lead = newest.and_then(|at| known.iter().position(|one| *one == Some(at)));
                let mut expected: Vec<usize> = lead.into_iter().collect();
                expected.extend((0..3).filter(|place| Some(*place) != lead));
                let expected: Vec<String> = expected.iter().map(ToString::to_string).collect();
                assert_eq!(order, expected, "{a:?} {b:?} {c:?}");
            }
        }
    }
}

#[test]
fn a_restart_keeps_what_was_told_until_another_tab_is_used() {
    assert_eq!(
        first([None; 3], Some((2, NOW - 60))),
        (vec!["2".into(), "0".into(), "1".into()], Some(NOW - 60))
    );
    assert_eq!(
        first([None, Some(NOW), None], Some((2, NOW - 60))).1,
        Some(NOW)
    );
    assert_eq!(
        first([None; 3], Some((7, NOW - 60))).1,
        None,
        "that page isn't open anymore"
    );
    assert_eq!(
        first([None; 3], Some((0, NOW + 60))).1,
        None,
        "a time still to come says nothing"
    );
}
