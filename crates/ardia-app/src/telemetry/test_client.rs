use serde_json::{Map, json};

pub(crate) use ardia_telemetry::test_client::*;
#[test]
fn launches_say_which_engine_the_app_was_built_against_only_by_the_known_names() {
    for known in ["exact", "nearest", "local", "unknown"] {
        assert_eq!(super::launch_props(Some(known))["engine_match"], known);
    }
    for odd in [
        None,
        Some(""),
        Some("EXACT"),
        Some("nearest "),
        Some("09fc41004ed8"),
    ] {
        assert!(
            super::launch_props(odd).get("engine_match").is_none(),
            "{odd:?}"
        );
    }
    assert!(super::launch_props(None).contains_key("memory_gb"));
}

#[test]
fn a_restarted_test_client_carries_no_counts_from_the_last_one() {
    let first = start(true);
    ardia_telemetry::counts::add_for(
        ardia_telemetry::consent_now().as_ref(),
        "cli_control_restored",
        1,
    );
    drop(first);
    let _second = start(true);
    let counts = ardia_telemetry::counts::take(ardia_telemetry::consent_now().as_ref());
    assert_eq!(counts.get("cli_control_restored"), None);
}

#[test]
fn the_watch_ended_notice_waits_for_a_window_and_shows_once() {
    let started = start(true);
    started.client.save_fields(Map::from_iter([(
        "watchEndedNotice".to_owned(),
        json!("FB-7"),
    )]));
    let store =
        crate::test_fixtures::fresh_store(ardia_state::ids::IdGen::with_launch("watch-notice"));
    assert!(!super::show_watch_notice(&store));
    assert_eq!(
        started.client.saved_text("watchEndedNotice").as_deref(),
        Some("FB-7")
    );
    let window = store
        .dispatch(ardia_state::Action::OpenWindow {
            kind: ardia_state::windows::WindowKind::Main,
            profile: None,
            url: Some("https://a.example/".into()),
            frame: None,
        })
        .unwrap()
        .window
        .unwrap();
    assert!(super::show_watch_notice(&store));
    assert!(!super::show_watch_notice(&store));
    assert_eq!(started.client.saved_text("watchEndedNotice"), None);
    let state = store.snapshot();
    let toasts = &state.window(window.as_str()).unwrap().chrome.toasts;
    assert_eq!(toasts.len(), 1);
    assert_eq!(
        toasts[0].message,
        "Sharing is off again\nThe 14 days you shared for FB-7 are over. Thanks for helping fix it."
    );
    assert_eq!(toasts[0].action.as_deref(), Some("openSettings:general"));
}

#[test]
fn freeze_event_activities_survive_telemetry_sanitization_without_host_masking() {
    for span in ardia_profile::Span::ALL {
        let hang = ardia_profile::Hang {
            at_ns: 1,
            us: 600_000,
            culprit: span.name(),
            ..ardia_profile::Hang::default()
        };
        let raw = ardia_profile::report::freeze_event(&hang, std::time::Duration::from_secs(10));
        let clean = ardia_telemetry::sanitize::clean_properties(&raw);
        let expected = ardia_profile::field_name(span.name());
        assert_eq!(
            clean.get("activity").and_then(serde_json::Value::as_str),
            Some(expected.as_str())
        );
    }
    for slot in ardia_profile::FrameSlot::ALL {
        let name = slot.trace_name(ardia_profile::FrameMetric::Frame);
        let hang = ardia_profile::Hang {
            at_ns: 1,
            us: 600_000,
            culprit: name,
            ..ardia_profile::Hang::default()
        };
        let raw = ardia_profile::report::freeze_event(&hang, std::time::Duration::from_secs(10));
        let clean = ardia_telemetry::sanitize::clean_properties(&raw);
        let expected = ardia_profile::field_name(name);
        assert_eq!(
            clean.get("activity").and_then(serde_json::Value::as_str),
            Some(expected.as_str())
        );
    }
}
