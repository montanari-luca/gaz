use ardia_shell::{NativeWidget, WidgetContext, WidgetEmitter};
use ardia_theme::tokens::{concentric, radius};
use gpui::{AnyElement, App, FontWeight, Hsla, SharedString, Window, div, prelude::*, px};
use serde_json::json;

use super::{MAX_MARKDOWN_BYTES, clip, color, styled};
use crate::plugins::markdown::{Block, Span, parse_markdown};
use crate::primitives::tokens::space;

pub(super) const MAX_QUOTES: usize = 4;

pub struct MarkdownWidget;

#[derive(Clone)]
struct MarkdownInk {
    text: Hsla,
    muted: Hsla,
    code: Hsla,
    link: Hsla,
    emitter: Option<WidgetEmitter>,
}

fn spans_text(id: &str, spans: &[Span], ink: &MarkdownInk) -> AnyElement {
    let mut text = String::new();
    let mut looks = Vec::new();
    let mut links = Vec::new();
    for span in spans {
        let from = text.len();
        text.push_str(&span.text);
        let range = from..text.len();
        if range.is_empty() {
            continue;
        }
        let linked = span.url.is_some();
        if span.bold || span.italic || span.code || linked {
            looks.push((
                range.clone(),
                gpui::HighlightStyle {
                    color: linked.then_some(ink.link),
                    font_weight: span.bold.then_some(FontWeight::SEMIBOLD),
                    font_style: span.italic.then_some(gpui::FontStyle::Italic),
                    background_color: span.code.then_some(ink.code),
                    ..Default::default()
                },
            ));
        }
        if let Some(url) = &span.url {
            links.push((range, url.clone()));
        }
    }
    let styled = gpui::StyledText::new(text).with_highlights(looks);
    match &ink.emitter {
        Some(emitter) if !links.is_empty() => {
            let emitter = emitter.clone();
            let (ranges, urls): (Vec<_>, Vec<_>) = links.into_iter().unzip();
            gpui::InteractiveText::new(SharedString::from(id.to_owned()), styled)
                .on_click(ranges, move |index, _, cx| {
                    cx.stop_propagation();
                    if let Some(url) = urls.get(index) {
                        emitter.emit("link", &json!(url));
                    }
                })
                .into_any_element()
        }
        _ => styled.into_any_element(),
    }
}

pub(crate) fn markdown_heading_size(level: u8) -> f32 {
    use crate::primitives::tokens::type_size;
    match level {
        1 => type_size::display(),
        2 => type_size::large(),
        3 => type_size::title(),
        _ => type_size::body(),
    }
}

fn block(id: &str, block: &Block, ink: &MarkdownInk, depth: usize) -> AnyElement {
    let (text, muted, code) = (ink.text, ink.muted, ink.code);
    match block {
        Block::Heading { level, spans } => div()
            .text_size(px(markdown_heading_size(*level)))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(text)
            .child(spans_text(id, spans, ink))
            .into_any_element(),
        Block::Paragraph(spans) => div()
            .text_size(px(crate::primitives::tokens::type_size::body()))
            .text_color(text)
            .child(spans_text(id, spans, ink))
            .into_any_element(),
        Block::Code { text: body, .. } => div()
            .w_full()
            .min_w_0()
            .p(px(space::M))
            .rounded(px(concentric(radius::control(), 2.0)))
            .bg(code)
            .text_size(px(crate::primitives::tokens::type_size::small()))
            .font_family(crate::look::mono_font())
            .text_color(text)
            .child(SharedString::from(body.clone()))
            .into_any_element(),
        Block::List { ordered, items } => div()
            .flex()
            .flex_col()
            .gap(px(space::XXS))
            .children(items.iter().enumerate().map(|(index, item)| {
                let marker = if *ordered {
                    format!("{}.", index + 1)
                } else {
                    item.marker.clone()
                };
                div()
                    .flex()
                    .gap(px(space::S))
                    .pl(px(12.0 * item.depth as f32))
                    .text_size(px(crate::primitives::tokens::type_size::body()))
                    .text_color(text)
                    .child(div().text_color(muted).child(SharedString::from(marker)))
                    .child(div().flex_1().min_w_0().child(spans_text(
                        &format!("{id}.{index}"),
                        &item.spans,
                        ink,
                    )))
            }))
            .into_any_element(),
        Block::Quote(blocks) if depth < MAX_QUOTES => {
            div()
                .pl(px(space::ML))
                .border_l_2()
                .border_color(muted)
                .flex()
                .flex_col()
                .gap(px(space::S))
                .children(blocks.iter().enumerate().map(|(index, inner)| {
                    self::block(&format!("{id}.{index}"), inner, ink, depth + 1)
                }))
                .into_any_element()
        }
        Block::Quote(_) | Block::Picture(_) => div().into_any_element(),
        Block::Rule => div().h(px(1.0)).bg(muted).into_any_element(),
    }
}

impl NativeWidget for MarkdownWidget {
    fn props_type(&self) -> &str {
        "{ source: string; selectable?: boolean; images?: boolean; size?: number; font?: \"sans\" | \"serif\" }"
    }

    fn events(&self) -> &[(&'static str, &'static str)] {
        &[("link", "string"), ("select", "string")]
    }

    fn doc(&self) -> Option<&str> {
        Some(
            "Renders markdown with Gaz's markdown parser. Links are pressable when it listens for link. With selectable, its text can be selected and copied, and its children float next to the selected text.",
        )
    }

    fn accepts_children(&self) -> bool {
        true
    }

    fn render(&self, cx: WidgetContext<'_>, window: &mut Window, app: &mut App) -> AnyElement {
        if cx.prop_bool("selectable") == Some(true) {
            return super::markdown_reading::render(cx, window, app);
        }
        let source = clip(cx.prop_str("source").unwrap_or(""), MAX_MARKDOWN_BYTES);
        let ink = MarkdownInk {
            text: color(&cx, "foreground"),
            muted: color(&cx, "muted"),
            code: color(&cx, "surface-hover"),
            link: color(&cx, "accent"),
            emitter: cx.emitter.listens("link").then(|| cx.emitter.clone()),
        };
        let id = format!("{:?}", cx.id);
        let blocks = parse_markdown(source);
        styled(
            div()
                .debug_selector(|| "shell-markdown".to_owned())
                .flex()
                .flex_col()
                .gap(px(space::M)),
            cx.style,
        )
        .children(
            blocks
                .iter()
                .enumerate()
                .map(|(index, item)| block(&format!("{id}.{index}"), item, &ink, 0)),
        )
        .into_any_element()
    }
}
