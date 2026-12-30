use gpui::{GlassSurfaceStyle, Hsla};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassRole {
    Control,
    Popover,
    Command,
    CommandBar,
    Sheet,
    Sidebar,
}

pub(crate) fn sheet_shell(corner: f32, base: Hsla) -> gpui::Div {
    super::liquid_glass_shell(corner, GlassRole::Sheet.tint(base, false))
}

impl GlassRole {
    pub const FLOATING_SIDEBAR_TINT: f32 = 0.7;
    pub const CONTROL: f32 = 0.4;
    pub const FLOATING_DARK: f32 = 0.35;
    pub const FLOATING_LIGHT: f32 = 0.15;

    pub const fn opacity(self, dark: bool) -> f32 {
        match self {
            Self::Control => Self::CONTROL,
            Self::Popover | Self::Command | Self::CommandBar if dark => Self::FLOATING_DARK,
            Self::Popover | Self::Command | Self::CommandBar => Self::FLOATING_LIGHT,
            Self::Sheet => 0.0,
            Self::Sidebar => 0.85,
        }
    }

    pub fn tint(self, base: Hsla, dark: bool) -> Hsla {
        Hsla {
            a: self.opacity(dark),
            ..base
        }
    }

    pub fn style(self, base: Hsla, dark: bool) -> GlassSurfaceStyle {
        GlassSurfaceStyle {
            tint: Some(self.tint(base, dark)),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERY_ROLE: [GlassRole; 6] = [
        GlassRole::Sheet,
        GlassRole::Control,
        GlassRole::Popover,
        GlassRole::Command,
        GlassRole::CommandBar,
        GlassRole::Sidebar,
    ];

    #[test]
    fn a_tint_changes_only_the_opacity_of_the_profile_color() {
        let base = gpui::hsla(0.6, 0.4, 0.3, 1.);
        for (role, dark) in EVERY_ROLE
            .map(|role| [(role, false), (role, true)])
            .concat()
        {
            let tint = role.tint(base, dark);
            assert_eq!((tint.h, tint.s, tint.l), (base.h, base.s, base.l));
            assert_eq!(tint.a, role.opacity(dark));
            assert!(tint.a < 1., "{role:?} dark {dark} lets nothing through");
        }
    }

    #[test]
    fn every_floating_surface_is_as_see_through_as_the_command_bar() {
        for dark in [false, true] {
            let bar = GlassRole::CommandBar.opacity(dark);
            for role in [GlassRole::Popover, GlassRole::Command] {
                assert_eq!(role.opacity(dark), bar, "{role:?} dark {dark}");
            }
            assert!(GlassRole::Sheet.opacity(dark) < bar);
            assert!(bar < GlassRole::Sidebar.opacity(dark));
        }
        const {
            assert!(
                GlassRole::FLOATING_LIGHT < GlassRole::FLOATING_DARK,
                "native light glass is already close to white"
            )
        };
    }
}
