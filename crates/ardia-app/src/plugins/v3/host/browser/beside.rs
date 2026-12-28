use std::sync::Arc;

use ardia_state::splits::SplitSide;
use ardia_state::{Action, BrowserState, WindowId};
use serde_json::Value;

use super::super::PluginCtx;

pub(super) fn side(asked: Option<&Value>) -> Result<Option<SplitSide>, String> {
    let Some(asked) = asked.filter(|asked| !asked.is_null()) else {
        return Ok(None);
    };
    asked
        .as_str()
        .and_then(SplitSide::from_key)
        .map(Some)
        .ok_or_else(|| "split must be left, right, top or bottom".to_owned())
}

pub(super) fn open(
    ctx: &Arc<PluginCtx>,
    state: &BrowserState,
    window: WindowId,
    side: SplitSide,
    url: String,
    background: Option<&Value>,
) -> Result<Value, String> {
    let front = state.active_tab(window.as_str()).map(|tab| tab.id.clone());
    let tab = ctx.env.dispatch(Action::OpenSplitPane {
        window,
        side,
        url: Some(url),
    })?;
    if background == Some(&Value::Bool(true))
        && let Some(front) = front
    {
        ctx.env.dispatch(Action::ActivateTab { tab: front })?;
    }
    Ok(tab.map_or(Value::Null, |tab| Value::String(tab.to_string())))
}
