use std::collections::BTreeMap;

use ardia_omnibox::safety::is_clean_id;
use ardia_theme::new_tab_background::{Background, find};
use ardia_theme::{ProfileTheme, RgbaColor};

use crate::theme_edit::parse_theme;

pub const NO_SPACE: &str = "default";
const MOST_SPACES: usize = 1_000;
const LONGEST: usize = 128 * 1024;

type Choices = BTreeMap<String, String>;

fn choices_of(raw: &str) -> Option<Choices> {
    if raw.len() > LONGEST {
        return None;
    }
    let choices: Choices = serde_json::from_str(raw).ok()?;
    let clean = |(space, background): (&String, &String)| {
        is_clean_id(space) && (background.is_empty() || is_clean_id(background))
    };
    (choices.len() <= MOST_SPACES && choices.iter().all(clean)).then_some(choices)
}

#[must_use]
pub fn is_background_choices(raw: &str) -> bool {
    choices_of(raw).is_some()
}

#[must_use]
pub fn chosen_background(choices: &str, space: Option<&str>) -> Option<&'static Background> {
    let choices = choices_of(choices)?;
    space
        .and_then(|space| choices.get(space))
        .or_else(|| choices.get(NO_SPACE))
        .and_then(|id| find(id))
}

#[must_use]
pub fn with_background(
    choices: &str,
    space: Option<&str>,
    background: Option<&str>,
) -> Option<String> {
    if background.is_some_and(|id| find(id).is_none()) {
        return None;
    }
    let mut choices = choices_of(choices).unwrap_or_default();
    choices.insert(
        space.unwrap_or(NO_SPACE).to_owned(),
        background.unwrap_or_default().to_owned(),
    );
    let raw = serde_json::to_string(&choices).ok()?;
    is_background_choices(&raw).then_some(raw)
}

#[must_use]
pub fn theme_for_background(
    background: &Background,
    theme: Option<&str>,
    swatch: RgbaColor,
) -> Option<ProfileTheme> {
    let current = theme
        .and_then(parse_theme)
        .unwrap_or_else(|| ProfileTheme::starting(swatch));
    background.suggested_theme(&current)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ardia_theme::new_tab_background::ALL;

    fn id(choices: &str, space: Option<&str>) -> Option<&'static str> {
        chosen_background(choices, space).map(|background| background.id)
    }

    #[test]
    fn each_space_keeps_its_own_background() {
        assert_eq!(id("{}", Some("work")), None);
        let one = with_background("{}", Some("work"), Some("nebula")).unwrap();
        let two = with_background(&one, Some("home"), Some("opal")).unwrap();
        assert_eq!(id(&two, Some("work")), Some("nebula"));
        assert_eq!(id(&two, Some("home")), Some("opal"));
        assert_eq!(id(&two, Some("school")), None);
        assert_eq!(id(&two, None), None);
        let none = with_background(&two, Some("work"), None).unwrap();
        assert_eq!(id(&none, Some("work")), None);
        assert_eq!(id(&none, Some("home")), Some("opal"));
    }

    #[test]
    fn a_choice_made_before_syncing_stays_until_a_space_has_its_own() {
        let alone = with_background("{}", None, Some("glacier")).unwrap();
        assert_eq!(id(&alone, None), Some("glacier"));
        assert_eq!(id(&alone, Some("work")), Some("glacier"));
        let off = with_background(&alone, Some("work"), None).unwrap();
        assert_eq!(id(&off, Some("work")), None);
        assert_eq!(id(&off, None), Some("glacier"));
    }

    #[test]
    fn an_unknown_background_shows_none_and_outlives_other_changes() {
        let newer = r#"{"work":"from-a-newer-gaz"}"#;
        assert!(is_background_choices(newer));
        assert_eq!(id(newer, Some("work")), None);
        let changed = with_background(newer, Some("home"), Some("opal")).unwrap();
        assert!(changed.contains("from-a-newer-gaz"));
        assert_eq!(with_background("{}", None, Some("from-a-newer-gaz")), None);
    }

    #[test]
    fn damaged_choices_are_refused_and_replaced() {
        for bad in [
            "",
            "[]",
            r#"{"a":1}"#,
            "{\"a\\u0000\":\"opal\"}",
            r#"{"":"opal"}"#,
        ] {
            assert!(!is_background_choices(bad), "{bad}");
            assert_eq!(id(bad, None), None);
            let fresh = with_background(bad, None, Some("opal")).unwrap();
            assert_eq!(id(&fresh, None), Some("opal"));
        }
    }

    #[test]
    fn a_matched_theme_is_not_offered_again() {
        let red = RgbaColor::hex(0xC1_575C);
        for background in &ALL {
            let Some(theme) = theme_for_background(background, None, red) else {
                continue;
            };
            let saved = theme.to_value().to_string();
            assert_eq!(
                theme_for_background(background, Some(&saved), red),
                None,
                "{}",
                background.id
            );
        }
        let polar = find("polar-night").unwrap();
        assert!(theme_for_background(polar, None, red).is_some());
    }
}
