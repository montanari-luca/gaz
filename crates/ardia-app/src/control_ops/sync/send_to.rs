use ardia_ui::sync_api::SendTo;
use serde_json::{Value, json};

const EVERY_DEVICE: &str = "all";

#[derive(Debug)]
pub(super) enum Sending {
    One(Value),
    Every(Vec<Value>),
}

fn id_of(device: &Value) -> &str {
    device["id"].as_str().unwrap_or_default()
}

impl Sending {
    pub(super) fn chosen(targets: Vec<Value>, asked: Option<&Value>) -> Option<Sending> {
        let named = targets.iter().find(|d| d.get("id") == asked).cloned();
        match named {
            Some(device) => Some(Sending::One(device)),
            None if asked.and_then(Value::as_str) == Some(EVERY_DEVICE) && !targets.is_empty() => {
                Some(Sending::Every(targets))
            }
            None => None,
        }
    }

    pub(super) fn to(&self) -> SendTo {
        match self {
            Sending::One(device) => SendTo::Device(id_of(device).to_owned()),
            Sending::Every(_) => SendTo::AllDevices,
        }
    }

    pub(super) fn answer(&self, queued: &[String]) -> Value {
        match self {
            Sending::One(device) => json!({ "ok": true, "device": device }),
            Sending::Every(devices) => {
                let sent: Vec<&Value> = devices
                    .iter()
                    .filter(|d| queued.iter().any(|id| id == id_of(d)))
                    .collect();
                json!({ "ok": true, "devices": sent })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_means_every_listed_device_and_a_device_id_still_means_that_one() {
        let phone = json!({ "id": "p1", "name": "iPhone", "kind": "phone" });
        let mac = json!({ "id": "m1", "name": "Studio", "kind": "mac" });
        let both = || vec![phone.clone(), mac.clone()];
        let one = Sending::chosen(both(), Some(&json!("m1"))).expect("one");
        assert_eq!(one.to(), SendTo::Device("m1".into()));
        assert_eq!(
            one.answer(&["m1".into()]),
            json!({ "ok": true, "device": mac })
        );
        let every = Sending::chosen(both(), Some(&json!("all"))).expect("every");
        assert_eq!(every.to(), SendTo::AllDevices);
        assert_eq!(
            every.answer(&["p1".into()]),
            json!({ "ok": true, "devices": [phone] }),
            "only what was queued is answered"
        );
        assert!(Sending::chosen(Vec::new(), Some(&json!("all"))).is_none());
        for asked in [
            None,
            Some(json!("")),
            Some(json!(["all"])),
            Some(json!("ALL")),
        ] {
            assert!(
                Sending::chosen(both(), asked.as_ref()).is_none(),
                "{asked:?}"
            );
        }
        let named = json!({ "id": "all", "name": "Odd", "kind": "mac" });
        let odd = Sending::chosen(vec![phone.clone(), named], Some(&json!("all"))).expect("odd");
        assert_eq!(odd.to(), SendTo::Device("all".into()));
    }
}
