use ardia_state::sync_api::RemoteTab;
use ardia_state::tab_commands::{Command, CommandNotice, PageAnswer, Stay, Verb};

use super::notices::told;

fn notice(verb: Verb, answer: Option<Vec<PageAnswer>>) -> CommandNotice {
    CommandNotice {
        key: "cmd:1".into(),
        device: Some("Studio".into()),
        command: Command {
            to: "there".into(),
            from: "here".into(),
            at: 0,
            verb,
            pages: vec!["https://a.example/".into()],
            answer,
        },
    }
}

fn said(verb: Verb, answer: Option<Vec<PageAnswer>>) -> Option<String> {
    told(&notice(verb, answer)).map(|(title, detail)| format!("{title} | {detail}"))
}

#[test]
fn every_answer_says_what_closed_and_why_the_rest_stayed() {
    let done = PageAnswer::default;
    let stays = PageAnswer::stays;
    for (verb, answer, expected) in [
        (
            Verb::Close,
            Some(vec![done()]),
            Some("Closed a Tab on Studio | It’s in Recently Closed there"),
        ),
        (
            Verb::Close,
            Some(vec![stays(Stay::Gone)]),
            Some("Nothing to Close on Studio | Already closed, or showing another page"),
        ),
        (
            Verb::Close,
            Some(vec![stays(Stay::Call)]),
            Some("Studio Kept a Tab Open | Using the camera, microphone or screen"),
        ),
        (
            Verb::Close,
            None,
            Some("Studio Didn’t Answer | The tab may still be open there"),
        ),
        (Verb::Bring, Some(vec![done(), stays(Stay::Gone)]), None),
        (
            Verb::Bring,
            Some(vec![
                stays(Stay::Unsaved),
                done(),
                stays(Stay::Pinned),
                stays(Stay::Pinned),
            ]),
            Some("Studio Kept 3 Tabs Open | Pinned there · May have unsaved changes"),
        ),
        (
            Verb::Bring,
            None,
            Some("Studio Didn’t Answer | Its tabs may still be open there too"),
        ),
        (Verb::Place, Some(vec![done()]), None),
        (Verb::Place, None, None),
    ] {
        assert_eq!(said(verb, answer).as_deref(), expected, "{verb:?}");
    }
    for why in Stay::ALL {
        let text = said(Verb::Close, Some(vec![stays(why)])).expect("a notice");
        assert!(text.len() > 30, "{text}");
    }
}

#[test]
fn only_pages_that_are_not_open_here_yet_are_opened() {
    let state = ardia_state::BrowserState::default();
    let tabs: Vec<RemoteTab> = ["https://a.example/", "https://a.example/"]
        .map(|url| RemoteTab {
            url: url.into(),
            title: String::new(),
        })
        .into();
    let home = ardia_state::ProfileId::default_profile();
    assert_eq!(super::new_tabs(&state, &home, &tabs), [0, 1]);
}
