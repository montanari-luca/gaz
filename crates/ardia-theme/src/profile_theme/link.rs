use super::{RgbaColor, Theme, shown_contrast};

const LINK_CONTRAST: f32 = 4.5;

impl Theme {
    pub fn bar_link(&self) -> RgbaColor {
        const STEPS: u8 = 20;
        let bar = self.opaque_surface(self.roles.ntp_bar_solid);
        let ink = self.readable_text(bar);
        (0..=STEPS)
            .map(|step| {
                self.roles
                    .accent
                    .opaque()
                    .mix(ink, f32::from(step) / f32::from(STEPS))
            })
            .find(|link| shown_contrast(*link, bar) >= LINK_CONTRAST)
            .unwrap_or(ink)
    }

    fn readable_text(&self, surface: RgbaColor) -> RgbaColor {
        [
            self.roles.text_primary.opaque(),
            RgbaColor::BLACK,
            RgbaColor::WHITE,
        ]
        .into_iter()
        .find(|ink| shown_contrast(*ink, surface) >= LINK_CONTRAST)
        .unwrap_or(RgbaColor::WHITE)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{ProfileColor, ThemeFamily};
    use super::*;

    #[test]
    fn a_link_on_the_new_tab_bar_reads_as_text_and_stays_an_accent() {
        for dark in [true, false] {
            let theme = Theme::preset(ThemeFamily::Preset(ProfileColor::Plum), dark);
            for bar in [theme.roles.ntp_bar_solid, RgbaColor::gray(0.5)] {
                let mut themed = theme.clone();
                themed.roles.ntp_bar_solid = bar;
                assert!(themed.bar_link().contrast_ratio(bar) >= LINK_CONTRAST);
            }
            let link = theme.bar_link();
            assert!(link.b > link.r, "dark={dark}: {}", link.to_hex());
        }
    }
}
