use gpui::AnyElement;

use super::{
    CaptionInk, CloseWith, Control, Metrics, Placement, Spot, WindowFrame, inked_caption_button,
};

pub const TITLE_METRICS: Metrics = Metrics {
    button: 46.0,
    height: 32.0,
    pitch: 46.0,
    lead: 0.0,
    glyph: 13.0,
    radius: 0.0,
};

pub const COMPACT_TITLE_METRICS: Metrics = Metrics {
    button: super::PITCH,
    pitch: super::PITCH,
    ..TITLE_METRICS
};

pub(super) fn windows_placement(shown: Vec<Control>, spot: Spot, frame: WindowFrame) -> Placement {
    match spot {
        Spot::FieldSidebar => Placement {
            header_menu: true,
            ..Placement::default()
        },
        Spot::ToolbarSidebar => Placement {
            corner: shown,
            header_menu: true,
            ..Placement::default()
        },
        Spot::Strip if frame.full_screen => Placement {
            spot: vec![Control::Menu],
            ..Placement::default()
        },
        Spot::BareToolbar if frame.full_screen => Placement::default(),
        Spot::Strip | Spot::BareToolbar => Placement {
            corner: [&[Control::Menu][..], &shown].concat(),
            ..Placement::default()
        },
        Spot::Bare => Placement::default(),
    }
}

pub fn title_width(count: usize) -> f32 {
    count as f32 * TITLE_METRICS.pitch
}

pub fn title_captions_in(
    m: Metrics,
    shown: &[Control],
    right: f32,
    ink: CaptionInk,
    close: &CloseWith,
) -> Vec<AnyElement> {
    let left = right - shown.len() as f32 * m.pitch;
    shown
        .iter()
        .enumerate()
        .map(|(index, control)| {
            let center = [
                left + index as f32 * m.pitch + m.button / 2.0,
                m.height / 2.0,
            ];
            inked_caption_button(*control, center, ink, m, std::rc::Rc::clone(close))
        })
        .collect()
}
