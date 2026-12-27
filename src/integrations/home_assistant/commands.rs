//! Closed light-only command contract.
use super::*;
use std::collections::HashSet;

const MAX_LIGHTS: usize = 32;

pub(super) fn valid_allowlist(ids: &[String]) -> bool {
    let mut seen = HashSet::new();
    ids.len() <= MAX_LIGHTS
        && ids
            .iter()
            .all(|id| catalogue::entity_domain(id) == Some("light") && seen.insert(id))
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Action {
    TurnOn,
    TurnOff,
}

impl Action {
    pub(super) fn service(self) -> &'static str {
        match self {
            Self::TurnOn => "turn_on",
            Self::TurnOff => "turn_off",
        }
    }

    pub(super) fn desired(self) -> &'static str {
        match self {
            Self::TurnOn => "on",
            Self::TurnOff => "off",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub(super) revision: String,
    confirm: bool,
    pub(super) entity_id: String,
    pub(super) action: Action,
}

pub(super) fn current_state<'a>(body: &'a Value, id: &str) -> Result<&'a str, ApiError> {
    let items = body.as_array().ok_or_else(unavailable)?;
    if items.len() > catalogue::MAX_ENTITIES || catalogue::entity_domain(id) != Some("light") {
        return Err(unavailable());
    }
    let mut matches = items
        .iter()
        .filter(|item| item["entity_id"].as_str() == Some(id));
    let state = matches
        .next()
        .and_then(|item| item["state"].as_str())
        .filter(|state| matches!(*state, "on" | "off"))
        .ok_or_else(unavailable)?;
    if matches.next().is_some() {
        return Err(unavailable());
    }
    Ok(state)
}

impl Request {
    pub(super) fn authorize(&self, allowed: &[String]) -> Result<(), ApiError> {
        if !self.confirm
            || catalogue::entity_domain(&self.entity_id) != Some("light")
            || !allowed.contains(&self.entity_id)
        {
            return Err(error(StatusCode::FORBIDDEN, "Éclairage non autorisé"));
        }
        Ok(())
    }

    pub(super) fn preview(&self, body: &Value) -> Result<Value, ApiError> {
        let state = current_state(body, &self.entity_id)?;
        Ok(json!({
            "entityId":self.entity_id,"domain":"light","service":self.action.service(),
            "currentState":state,"desiredState":self.action.desired(),
            "alreadySatisfied":state==self.action.desired(),
            "previewOnly":true,"dispatched":false,"executionAllowed":false,
            "private":true,"revision":self.revision
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_contract_refuses_other_domains_and_unlisted_or_ambiguous_lights() {
        let allowed = vec!["light.room".to_owned()];
        assert!(valid_allowlist(&allowed));
        assert!(valid_allowlist(&[]));
        assert!(!valid_allowlist(&["switch.outlet".into()]));
        assert!(!valid_allowlist(&[allowed[0].clone(), allowed[0].clone()]));
        assert!(!valid_allowlist(&vec!["light.room".into(); MAX_LIGHTS + 1]));
        let request =
            json!({"revision":"fixture","confirm":true,"entityId":"light.room","action":"turnOn"});
        let input: Request = serde_json::from_value(request.clone()).unwrap();
        assert!(input.authorize(&[]).is_err());
        assert!(input.authorize(&allowed).is_ok());
        let body = json!([{"entity_id":"light.room","state":"off"}]);
        let result = input.preview(&body).unwrap();
        assert_eq!(result["service"], "turn_on");
        assert_eq!(result["desiredState"], "on");
        assert_eq!(result["dispatched"], false);
        assert!(input.preview(&json!([])).is_err());
        assert!(input
            .preview(&json!([{"entity_id":"light.room","state":"unavailable"}]))
            .is_err());
        assert!(input
            .preview(&json!([body[0].clone(), body[0].clone()]))
            .is_err());
        for (field, value) in [
            ("action", json!("toggle")),
            ("service", json!("turn_on")),
            ("target", json!("all")),
        ] {
            let mut invalid = request.clone();
            invalid[field] = value;
            assert!(serde_json::from_value::<Request>(invalid).is_err());
        }
    }
}
