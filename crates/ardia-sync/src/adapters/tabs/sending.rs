use ardia_state::sync::SyncDoc;
use ardia_state::sync_api::SendTo;
use ardia_state::{BrowserState, ProfileId, TabId};
use ardia_sync_protocol::place::{PLACE, Place};
use ardia_sync_protocol::tabs::{MAX_SENT_TITLE, sendable_url};
use serde_json::{Map, Value, json};

use crate::adapters::SEND;
use crate::{Scopes, profile_scope, summary};

#[derive(Clone, Debug, PartialEq)]
pub struct SendRecord {
    pub u: String,
    pub t: String,
    pub to: String,
    pub from: String,
    pub at: i64,
    pub place: Option<Place>,
}

impl SendRecord {
    pub fn to_value(&self) -> Value {
        let mut value =
            json!({ "u": self.u, "t": self.t, "to": self.to, "from": self.from, "at": self.at });
        if let Some(place) = &self.place {
            value[PLACE] = place.to_value();
        }
        value
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SentPage {
    pub profile: ProfileId,
    pub url: String,
    pub title: String,
    pub place: Option<Place>,
}

impl SentPage {
    pub fn of(state: &BrowserState, tab: &TabId) -> Option<SentPage> {
        let tab = state.tab(tab.as_str())?;
        let title = tab
            .custom_title
            .clone()
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| tab.title.clone());
        Some(SentPage {
            profile: tab.profile_id.clone(),
            url: tab.url.clone(),
            title,
            place: None,
        })
    }
}

pub fn send_record(value: Option<&Value>) -> Option<SendRecord> {
    let v = value?.as_object()?;
    let to = v.get("to")?.as_str()?.to_owned();
    let from = v.get("from")?.as_str()?.to_owned();
    let u = v
        .get("u")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let t: String = v
        .get("t")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .encode_utf16()
        .take(MAX_SENT_TITLE)
        .collect::<Vec<u16>>()
        .pipe_utf16();
    let at = v
        .get("at")
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite())
        .map_or(0, |n| n as i64);
    let place = Place::from_value(v.get(PLACE));
    Some(SendRecord {
        u,
        t,
        to,
        from,
        at,
        place,
    })
}

trait PipeUtf16 {
    fn pipe_utf16(self) -> String;
}

impl PipeUtf16 for Vec<u16> {
    fn pipe_utf16(self) -> String {
        String::from_utf16_lossy(&self)
    }
}

pub(super) fn ledger_of(doc: &SyncDoc, scope: &str) -> (Map<String, Value>, Map<String, Value>) {
    let ledger = doc.extra.get("sends").and_then(|s| s.get(scope));
    let outgoing = ledger
        .and_then(|l| l.get("outgoing"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let received = ledger
        .and_then(|l| l.get("received"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    (outgoing, received)
}

pub(super) fn store_ledger(
    doc: &mut SyncDoc,
    scope: &str,
    outgoing: Map<String, Value>,
    received: Map<String, Value>,
) {
    let mut sends = doc
        .extra
        .get("sends")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    sends.insert(
        scope.to_owned(),
        json!({ "outgoing": outgoing, "received": received }),
    );
    doc.extra.insert("sends".into(), Value::Object(sends));
}

pub fn queue_send(
    doc: &mut SyncDoc,
    scopes: &Scopes,
    page: &SentPage,
    to: &SendTo,
    now: i64,
) -> Vec<String> {
    let Some(link) = doc.profiles.get(page.profile.as_str()).cloned() else {
        return Vec::new();
    };
    let Some(me) = doc.device_id.clone() else {
        return Vec::new();
    };
    if !sendable_url(&page.url) {
        return Vec::new();
    }
    let devices: Vec<String> = summary::send_targets(doc, scopes, &page.profile, now)
        .into_iter()
        .map(|target| target.id)
        .filter(|id| to.takes(id))
        .collect();
    if devices.is_empty() {
        return devices;
    }
    let scope = profile_scope(&link.sync_id);
    let (mut outgoing, received) = ledger_of(doc, &scope);
    for device in &devices {
        let send = SendRecord {
            u: page.url.clone(),
            t: page.title.clone(),
            to: device.clone(),
            from: me.clone(),
            at: now,
            place: page.place.clone(),
        };
        outgoing.insert(
            format!("{SEND}{}", uuid::Uuid::new_v4().hyphenated()),
            send.to_value(),
        );
    }
    store_ledger(doc, &scope, outgoing, received);
    devices
}
