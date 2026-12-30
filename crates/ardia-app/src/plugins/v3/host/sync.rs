use std::sync::Arc;

use ardia_shell::{HostModule, Signature};
use ardia_sync::adapters::items::shelf::{Listed, Open};
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::{PluginCtx, options_arg, text_arg};
use crate::plugins::v3::capabilities::Capability;

const MODULE: &str = "ardia/sync";
const CHANGED: &str = "changed";
const ITEM: &str = "{ key: string; value: unknown; version: string; edited: number; copyOf: string | null; from: string | null; stays: \"tooLong\" | \"noRoom\" | null }";
const NOT_DECLARED: &str = "add \"sync\": true to capabilities in plugin.json to use ardia/sync";
const NOWHERE: &str = "Gaz has no folder to keep synced items in";

#[derive(Default)]
struct Held(Mutex<Option<Arc<Open>>>);

impl Held {
    fn open(&self, ctx: &Arc<PluginCtx>) -> Result<Arc<Open>, String> {
        if !ctx.manifest.capabilities.has(Capability::Sync) {
            return Err(NOT_DECLARED.into());
        }
        let mut held = self.0.lock();
        if let Some(open) = &*held {
            return Ok(Arc::clone(open));
        }
        let items = ctx.env.synced_items().ok_or(NOWHERE)?;
        let told = Arc::downgrade(ctx);
        let open = items
            .open(&ctx.id, move |keys| {
                if let Some(ctx) = told.upgrade() {
                    ctx.emit(MODULE, CHANGED, &json!({ "keys": keys }));
                }
            })
            .map_err(|error| format!("its synced items couldn't be read: {error}"))?;
        let open = Arc::new(open);
        let closing = Arc::clone(&open);
        ctx.teardown.on_close(Box::new(move || closing.close()));
        *held = Some(Arc::clone(&open));
        ctx.env.synced_items_edited();
        Ok(open)
    }
}

fn shown(item: Listed) -> Value {
    json!({
        "key": item.key,
        "value": item.value,
        "version": item.version,
        "edited": item.edited,
        "copyOf": item.copy_of,
        "from": item.from,
        "stays": item.stays.map(|stays| stays.as_str()),
    })
}

pub fn module(ctx: &Arc<PluginCtx>) -> HostModule {
    let held: Arc<Held> = Arc::default();
    let (list_ctx, listing) = (Arc::clone(ctx), Arc::clone(&held));
    let (get_ctx, getting) = (Arc::clone(ctx), Arc::clone(&held));
    let (put_ctx, putting) = (Arc::clone(ctx), Arc::clone(&held));
    let (remove_ctx, removing) = (Arc::clone(ctx), held);
    HostModule::new(MODULE)
        .doc("Items kept on this computer and, while Sync is on, the same on the person's other computers. An edit made elsewhere that this one hadn't seen is kept as a copy. Needs the sync capability.")
        .async_fn(
            "list",
            Signature::new().returns(format!("({ITEM})[]")),
            move |_, responder| {
                let held = Arc::clone(&listing);
                list_ctx.io(responder, move |ctx| {
                    let items = held.open(ctx)?.list();
                    Ok(items.into_iter().map(shown).collect())
                });
            },
        )
        .async_fn(
            "get",
            Signature::new()
                .param("key", "string")
                .returns(format!("({ITEM}) | null")),
            move |args, responder| {
                let held = Arc::clone(&getting);
                get_ctx.io(responder, move |ctx| {
                    let item = held.open(ctx)?.get(&text_arg(&args, 0, "key")?);
                    Ok(item.map_or(Value::Null, shown))
                });
            },
        )
        .async_fn(
            "put",
            Signature::new()
                .param("key", "string")
                .param("value", "unknown")
                .opt_param("options", "{ version?: string | null; edited?: number }")
                .returns(ITEM),
            move |args, responder| {
                let held = Arc::clone(&putting);
                put_ctx.io(responder, move |ctx| {
                    let key = text_arg(&args, 0, "key")?;
                    let value = args.get(1).cloned().unwrap_or(Value::Null);
                    let options = options_arg(&args, 2);
                    let seen = options.get("version").and_then(Value::as_str);
                    let now = ardia_state::store::now_ms();
                    let open = held.open(ctx)?;
                    let moved_in = options.get("edited").and_then(Value::as_i64);
                    let at = moved_in
                        .filter(|at| (1..now).contains(at) && open.get(&key).is_none())
                        .unwrap_or(now);
                    let saved = open.put(&key, value, seen, at);
                    let saved = saved.map_err(|problem| problem.to_string())?;
                    ctx.env.synced_items_edited();
                    Ok(shown(saved))
                });
            },
        )
        .async_fn(
            "remove",
            Signature::new().param("key", "string").returns("boolean"),
            move |args, responder| {
                let held = Arc::clone(&removing);
                remove_ctx.io(responder, move |ctx| {
                    let key = text_arg(&args, 0, "key")?;
                    let removed = held
                        .open(ctx)?
                        .remove(&key, ardia_state::store::now_ms())
                        .map_err(|problem| problem.to_string())?;
                    if removed {
                        ctx.env.synced_items_edited();
                    }
                    Ok(Value::Bool(removed))
                });
            },
        )
        .event(CHANGED, "{ keys: string[] }")
}
