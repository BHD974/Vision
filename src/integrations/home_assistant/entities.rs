//! Bounded administrator-only state projection. No raw attributes or arbitrary text states.
use super::*;
use std::collections::HashSet;

pub(super) const MAX_ENTITIES: usize = 4096;
const PAGE_SIZE: usize = 100;
const MAX_ID_BYTES: usize = 128;
const MAX_STATE_BYTES: usize = 64;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    pub(super) confirm: bool,
    pub(super) revision: String,
    #[serde(default)]
    pub(super) offset: usize,
}

pub(super) fn entity_domain(id: &str) -> Option<&str> {
    let (domain, name) = id.split_once('.')?;
    if id.len() > MAX_ID_BYTES
        || name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return None;
    }
    match domain {
        "light" | "switch" | "sensor" | "binary_sensor" | "climate" | "fan" | "cover" => {
            Some(domain)
        }
        _ => None,
    }
}

fn state(value: &Value) -> Option<Value> {
    let text = value.as_str()?;
    if text.len() > MAX_STATE_BYTES {
        return None;
    }
    match text {
        "on" | "off" | "unknown" | "unavailable" | "open" | "closed" | "opening" | "closing"
        | "heat" | "cool" | "heat_cool" | "auto" | "dry" | "fan_only" => Some(json!(text)),
        _ => text
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())
            .map(|number| json!(number)),
    }
}

fn unit(value: &Value) -> Option<&str> {
    let text = value.as_str()?;
    match text {
        "°C" | "°F" | "%" | "W" | "kW" | "Wh" | "kWh" | "V" | "A" | "lx" | "hPa" | "ppm"
        | "µg/m³" | "m/s" | "km/h" => Some(text),
        _ => None,
    }
}

pub(super) fn project(body: Value, offset: usize) -> Result<Value, ApiError> {
    let items = body.as_array().ok_or_else(unavailable)?;
    if items.len() > MAX_ENTITIES {
        return Err(unavailable());
    }
    let mut seen = HashSet::new();
    let mut entities = Vec::new();
    for item in items {
        let Some(id) = item["entity_id"].as_str() else {
            continue;
        };
        let Some(domain) = entity_domain(id) else {
            continue;
        };
        if !seen.insert(id) {
            return Err(unavailable());
        }
        let value = state(&item["state"]);
        entities.push(json!({
            "entityId":id,"domain":domain,"state":value,
            "stateSupported":value.is_some(),
            "unit":unit(&item["attributes"]["unit_of_measurement"])
        }));
    }
    entities.sort_unstable_by(|a, b| a["entityId"].as_str().cmp(&b["entityId"].as_str()));
    let total = entities.len();
    let omitted = items.len() - total;
    let page: Vec<_> = entities.into_iter().skip(offset).take(PAGE_SIZE).collect();
    let next = offset.saturating_add(page.len());
    Ok(json!({
        "source":"homeAssistant","readOnly":true,"private":true,
        "entityAccessVerified":true,"commandsEnabled":false,
        "total":total,"omitted":omitted,"offset":offset,
        "nextOffset":(next < total).then_some(next),
        "snapshot":"freshPerRequest","entities":page
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_excludes_sensitive_domains_and_untrusted_attributes() {
        let value = project(
            json!([
                {"entity_id":"sensor.temperature","state":"23.5","attributes":{
                    "unit_of_measurement":"°C","private":"fixture-secret"}},
                {"entity_id":"light.room","state":"on"},
                {"entity_id":"sensor.message","state":"fixture-secret"},
                {"entity_id":"lock.front","state":"locked"},
                {"entity_id":"camera.room","state":"on"},
                {"entity_id":"sensor.bad/path","state":"on"}
            ]),
            0,
        )
        .unwrap();
        assert_eq!(value["total"], 3);
        assert_eq!(value["omitted"], 3);
        assert_eq!(value["entities"][0]["entityId"], "light.room");
        assert_eq!(value["entities"][1]["stateSupported"], false);
        assert_eq!(value["entities"][2]["state"], 23.5);
        assert_eq!(value["entities"][2]["unit"], "°C");
        assert!(!value.to_string().contains("fixture-secret"));
        assert!(!value.to_string().contains("lock.front"));
    }

    #[test]
    fn duplicate_and_oversized_catalogues_fail_closed_and_pages_are_bounded() {
        let entry = json!({"entity_id":"light.room","state":"on"});
        assert!(project(json!([entry.clone(), entry]), 0).is_err());
        assert!(project(json!(vec![Value::Null; MAX_ENTITIES + 1]), 0).is_err());
        assert!(project(json!({"states":[]}), 0).is_err());
        let items: Vec<_> = (0..101)
            .map(|i| json!({"entity_id":format!("light.room_{i:03}"),"state":"off"}))
            .collect();
        let first = project(json!(items), 0).unwrap();
        assert_eq!(first["entities"].as_array().unwrap().len(), PAGE_SIZE);
        assert_eq!(first["nextOffset"], 100);
        let last = project(json!(items), 100).unwrap();
        assert_eq!(last["entities"].as_array().unwrap().len(), 1);
        assert!(last["nextOffset"].is_null());
    }
}
