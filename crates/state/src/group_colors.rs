use crate::groups::{GroupColor, Groups, TabGroup};
use crate::ids::ProfileId;

const FRESH_COLORS: [GroupColor; 8] = [
    GroupColor::Blue,
    GroupColor::Red,
    GroupColor::Yellow,
    GroupColor::Green,
    GroupColor::Pink,
    GroupColor::Purple,
    GroupColor::Cyan,
    GroupColor::Orange,
];

fn fresh_color(groups: &Groups, profile: &ProfileId, seed: &str) -> GroupColor {
    let uses = |color: GroupColor| {
        groups
            .values()
            .filter(|group| group.profile_id == *profile && group.color == Some(color))
            .count()
    };
    let fewest = FRESH_COLORS.into_iter().map(uses).min().unwrap_or(0);
    let open: Vec<GroupColor> = FRESH_COLORS
        .into_iter()
        .filter(|color| uses(*color) == fewest)
        .collect();
    let mixed = seed.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    open[((mixed ^ (mixed >> 32)) % open.len() as u64) as usize]
}

pub fn start(group: &mut TabGroup, name: &str, groups: &Groups) {
    group.name = name.trim().to_owned();
    group.color = Some(fresh_color(groups, &group.profile_id, group.id.as_str()));
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::Arc;

    use super::*;
    use crate::ids::{GroupId, WindowId};

    fn made_in(id: &GroupId) -> TabGroup {
        TabGroup::new(
            id.clone(),
            WindowId::new("w1"),
            ProfileId::default_profile(),
            Vec::new(),
            0,
        )
    }

    #[test]
    fn fresh_colors_differ_until_every_color_is_used() {
        let mut groups = Groups::new();
        let mut seen = HashSet::new();
        for n in 0..FRESH_COLORS.len() {
            let color = fresh_color(&groups, &ProfileId::default_profile(), &format!("g-x-{n}"));
            assert!(seen.insert(color), "{color:?} came twice");
            let id = GroupId::new(format!("g{n}"));
            let mut made = made_in(&id);
            made.color = Some(color);
            groups.insert(id, Arc::new(made));
        }
        assert!(!seen.contains(&GroupColor::Grey) && !seen.contains(&GroupColor::NoColor));
    }

    #[test]
    fn the_first_color_varies_between_launches() {
        let first: HashSet<GroupColor> = (0..64)
            .map(|launch| {
                let ids = crate::IdGen::with_launch(format!("launch{launch}"));
                fresh_color(
                    &Groups::new(),
                    &ProfileId::default_profile(),
                    ids.group().as_str(),
                )
            })
            .collect();
        assert_eq!(first.len(), FRESH_COLORS.len());
    }

    #[test]
    fn a_started_group_has_its_name_and_a_color() {
        let mut group = made_in(&GroupId::new("g1"));
        start(&mut group, "  Trip ", &Groups::new());
        assert_eq!(group.name, "Trip");
        assert!(
            group
                .color
                .is_some_and(|color| FRESH_COLORS.contains(&color))
        );
    }
}
