//! Read the exact Seerr receipt after the durable submission boundary.
use super::{
    auth::{GrantedCredential, GrantedOrigin},
    operation::Operation,
    proposal::{Proposal, ProposalKind},
    *,
};
use crate::{
    arr_client::{ArrClient, ReadErrors},
    models::RadarrSettings,
};

const ERRORS: ReadErrors = ReadErrors {
    transport: "Relecture Seerr inaccessible",
    status: "Relecture Seerr refusée",
    json: "Relecture Seerr invalide",
};

fn unknown(id: u64) -> Value {
    json!({"requestId":id,"observation":"unknown","requestState":"unknown",
        "mediaAvailability":"unknown"})
}

fn exact_seasons(expected: &Value, observed: &Value) -> bool {
    let (Some(expected), Some(observed)) = (expected.as_array(), observed.as_array()) else {
        return false;
    };
    expected.len() == observed.len()
        && expected.iter().all(|number| {
            number.as_u64().is_some_and(|id| id > 0)
                && observed
                    .iter()
                    .filter(|row| row["seasonNumber"] == *number)
                    .count()
                    == 1
        })
}

fn availability(value: &Value) -> &'static str {
    match value.as_u64() {
        Some(1..=3) => "not_available",
        Some(4) => "partial",
        Some(5) => "available",
        _ => "unknown",
    }
}

fn season_availability(args: &Value, media: &Value, key: &str) -> Value {
    let Some(numbers) = args["seasons"].as_array() else {
        return Value::Null;
    };
    json!(numbers
        .iter()
        .map(|number| {
            let mut rows = media["seasons"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|row| row["seasonNumber"] == *number);
            let state = match (rows.next(), rows.next()) {
                (Some(row), None) => availability(&row[key]),
                _ => "unknown",
            };
            json!({"seasonNumber":number,"availability":state})
        })
        .collect::<Vec<_>>())
}

fn project(input: &Value, id: u64, row: &Value) -> Value {
    let args = &input["args"];
    if row["id"] != id
        || row["type"] != args["mediaType"]
        || row["is4k"] != args["is4k"]
        || row["media"]["tmdbId"] != args["mediaId"]
        || row["requestedBy"]["id"] != input["account_id"]
        || row
            .get("serverId")
            .is_some_and(|server| server != &args["serverId"])
        || (args["mediaType"] == "tv" && !exact_seasons(&args["seasons"], &row["seasons"]))
    {
        return unknown(id);
    }
    let request = match row["status"].as_u64() {
        Some(1) => "pending",
        Some(2) => "approved",
        Some(3) => "declined",
        Some(4) => "failed",
        Some(5) => "completed",
        _ => "unknown",
    };
    let key = if args["is4k"] == true {
        "status4k"
    } else {
        "status"
    };
    // Aggregate media availability is not proof of any individual season.
    json!({"requestId":id,"observation":"confirmed","requestState":request,
        "mediaAvailability":availability(&row["media"][key]),"availabilityScope":"aggregateMedia",
        "seasonAvailability":season_availability(args, &row["media"], key)})
}

async fn authorized(
    c: &Shared,
    origin: &GrantedOrigin,
    credential: &GrantedCredential,
    expected: &RadarrSettings,
) -> bool {
    let settings = c.gateway.settings.read().await;
    let allowed = settings.mcp_enabled
        && credential.still_authorized(&settings, origin, "mcp")
        && credential.still_authorized(&settings, origin, "execute_seerr_request");
    drop(settings);
    allowed
        && c.seerr
            .read()
            .await
            .as_ref()
            .is_some_and(|value| value.url == expected.url && value.api_key == expected.api_key)
}

/// Observes a receipt once without allowing another write or losing the stored ID.
pub(super) async fn read(
    c: &Shared,
    origin: &GrantedOrigin,
    credential: &GrantedCredential,
    settings: &RadarrSettings,
    input: &Value,
    id: u64,
) -> Value {
    if !authorized(c, origin, credential, settings).await {
        return unknown(id);
    }
    let fetch = async {
        let client = ArrClient::new(settings, c.network_policy).await?;
        let path = format!("/api/v1/request/{id}");
        client.get_json::<Value>(&path, ERRORS).await
    };
    let Ok(Ok(row)) = tokio::time::timeout(std::time::Duration::from_secs(5), fetch).await else {
        return unknown(id);
    };
    if !authorized(c, origin, credential, settings).await {
        return unknown(id);
    }
    project(input, id, &row)
}

fn saved_input(item: &Proposal) -> Option<(Value, Vec<u8>)> {
    let data: Value = serde_json::from_str(&item.input.consequences).ok()?;
    let intent: Operation = serde_json::from_value(data["intent"].clone()).ok()?;
    let binding: Vec<u8> = serde_json::from_value(data["installation_binding"].clone()).ok()?;
    let input = operation_confirmation::seerr_input(&intent)?;
    let target = item.input.target.as_ref()?;
    let args = &input["args"];
    let kind = if args["mediaType"] == "tv" {
        "series"
    } else {
        "movie"
    };
    if !intent.valid()
        || binding.len() != 32
        || target.source != "tmdb"
        || target.media_type != kind
        || args["mediaId"] != target.external_id
        || args.get("seasons").cloned() != item.input.seasons.as_ref().map(|rows| json!(rows))
    {
        return None;
    }
    Some((input, binding))
}

fn binding_matches(
    credential: &GrantedCredential,
    settings: &RadarrSettings,
    expected: &[u8],
) -> bool {
    let Ok(bytes) =
        serde_json::to_vec(&("seerr-installation-v1", &settings.url, &settings.api_key))
    else {
        return false;
    };
    credential
        .confirmation_mac(&bytes)
        .is_some_and(|actual| crate::security::session::constant_time_eq(expected, &actual))
}

/// Reads a saved receipt only on the originally bound installation and credential.
pub(super) async fn read_saved(
    c: &Shared,
    origin: &GrantedOrigin,
    credential: &GrantedCredential,
    item: &Proposal,
) -> Option<Value> {
    let id = item.execution_request_id?;
    if item.input.kind != ProposalKind::SeerrRequest {
        return None;
    }
    let Some((input, binding)) = saved_input(item) else {
        return Some(unknown(id));
    };
    let Some(settings) = c.seerr.read().await.clone() else {
        return Some(unknown(id));
    };
    if !binding_matches(credential, &settings, &binding) {
        return Some(unknown(id));
    }
    Some(read(c, origin, credential, &settings, &input, id).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_readback_distinguishes_approval_availability_and_unknown_identity() {
        let input = json!({"account_id":7,"args":{"mediaType":"tv","mediaId":42,
            "is4k":true,"serverId":0,"seasons":[1,3]}});
        let row = json!({"id":8,"type":"tv","is4k":true,"serverId":0,
            "status":2,"requestedBy":{"id":7,"email":"private"},
            "media":{"tmdbId":42,"status":5,"status4k":3},
            "seasons":[{"seasonNumber":3},{"seasonNumber":1}]});
        let observed = project(&input, 8, &row);
        assert_eq!(observed["requestState"], "approved");
        assert_eq!(observed["mediaAvailability"], "not_available");
        assert!(!observed.to_string().contains("private"));
        assert_eq!(observed["seasonAvailability"][0]["availability"], "unknown");
        let mut per_season = row.clone();
        per_season["media"]["seasons"] = json!([
            {"seasonNumber":1,"status":5,"status4k":5},
            {"seasonNumber":3,"status":5,"status4k":1}
        ]);
        let details = project(&input, 8, &per_season);
        assert_eq!(
            details["seasonAvailability"][0]["availability"],
            "available"
        );
        assert_eq!(
            details["seasonAvailability"][1]["availability"],
            "not_available"
        );
        per_season["media"]["seasons"][1]["seasonNumber"] = json!(1);
        assert_eq!(
            project(&input, 8, &per_season)["seasonAvailability"][0]["availability"],
            "unknown"
        );
        let mut complete = row.clone();
        complete["media"]["status4k"] = json!(5);
        assert_eq!(
            project(&input, 8, &complete)["mediaAvailability"],
            "available"
        );
        for (field, wrong) in [
            ("id", json!(9)),
            ("is4k", json!(false)),
            ("requestedBy", json!({"id":9})),
            ("seasons", json!([{"seasonNumber":1},{"seasonNumber":1}])),
        ] {
            let mut changed = row.clone();
            changed[field] = wrong;
            assert_eq!(project(&input, 8, &changed), unknown(8));
        }
    }
}
