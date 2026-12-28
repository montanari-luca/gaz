use std::sync::Arc;

use ardia_shell::{Responder, Signature};
use ardia_state::Action;
use serde_json::Value;

use super::super::{PluginCtx, text_arg};
use super::visible_tab;
use crate::control_ops::{icon_value, utf16_len};

const MAX_LABEL: usize = 200;

pub(super) fn signature() -> Signature {
    Signature::new()
        .param("tabId", "string")
        .param("look", "{ title?: string | null; icon?: string | null }")
        .returns("void")
}

fn title(asked: &Value) -> Result<Option<String>, String> {
    match asked {
        Value::Null => Ok(None),
        Value::String(text)
            if utf16_len(text) <= MAX_LABEL && !text.chars().any(char::is_control) =>
        {
            let text = text.trim();
            Ok((!text.is_empty()).then(|| text.to_owned()))
        }
        _ => Err(format!(
            "title must be null or at most {MAX_LABEL} characters without control characters"
        )),
    }
}

fn icon(asked: &Value) -> Result<Option<String>, String> {
    icon_value(asked)
        .filter(|_| asked != "none")
        .map(|icon| icon.as_str().map(str::to_owned))
        .ok_or_else(|| {
            "icon must be null, an emoji from Gaz's picker or symbol:<SF Symbol name>".to_owned()
        })
}

fn labelled(ctx: &Arc<PluginCtx>, args: &[Value]) -> Result<Value, String> {
    let tab = visible_tab(ctx, &text_arg(args, 0, "tabId")?)?;
    let look = args.get(1).unwrap_or(&Value::Null);
    let title = look.get("title").map(title).transpose()?;
    let icon = look.get("icon").map(icon).transpose()?;
    ctx.audit.record("tabs", &format!("label {tab}"));
    if let Some(title) = title {
        ctx.env.dispatch(Action::RenameTab {
            tab: tab.clone(),
            title,
        })?;
    }
    if let Some(icon) = icon {
        ctx.env.dispatch(Action::SetTabIcon { tab, icon })?;
    }
    Ok(Value::Null)
}

pub(super) fn job(ctx: &Arc<PluginCtx>) -> impl Fn(Vec<Value>, Responder) + Send + Sync + 'static {
    let ctx = Arc::clone(ctx);
    move |args, responder| ctx.io(responder, move |ctx| labelled(ctx, &args))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_label_is_short_plain_text_and_a_known_icon() {
        assert_eq!(
            title(&json!("  New Chat ")).unwrap(),
            Some("New Chat".to_owned())
        );
        assert_eq!(title(&json!(" ")).unwrap(), None);
        assert_eq!(title(&Value::Null).unwrap(), None);
        for bad in [json!("a\u{7}b"), json!("x".repeat(MAX_LABEL + 1)), json!(4)] {
            assert!(title(&bad).is_err(), "{bad}");
        }
        assert_eq!(
            icon(&json!("symbol:bubble.left")).unwrap(),
            Some("symbol:bubble.left".to_owned())
        );
        assert_eq!(icon(&Value::Null).unwrap(), None);
        for bad in [json!("none"), json!("symbol:../x"), json!("abc"), json!(1)] {
            assert!(icon(&bad).is_err(), "{bad}");
        }
    }
}
