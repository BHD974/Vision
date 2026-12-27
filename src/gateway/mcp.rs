//! Optional stateless JSON-RPC MCP transport, sharing Gateway authorization.
use super::{
    auth::{GrantedCredential, GrantedOrigin, GrantedScopes},
    *,
};
use axum::{extract::Query, Extension};

#[path = "mcp_media.rs"]
mod media;
#[path = "mcp_media_search.rs"]
mod media_search;
#[path = "mcp_proposal_status.rs"]
mod proposal_status;

#[path = "mcp_catalog.rs"]
mod catalog;
#[path = "mcp_insights.rs"]
mod insights;
use catalog::{rpc_error, schema, TOOLS};
#[path = "mcp_arr_candidates.rs"]
mod arr_candidates;
pub(super) use arr_candidates::{
    candidate_reference, fingerprint, override_reasons, review, review_checked,
};
#[path = "mcp_arr_history.rs"]
mod arr_history;
#[path = "mcp_arr_lookup.rs"]
mod arr_lookup;
#[path = "mcp_arr_profiles.rs"]
mod arr_profiles;
#[path = "mcp_catalog_index.rs"]
mod catalog_index;
#[path = "mcp_collections.rs"]
mod collections;
#[path = "mcp_compare.rs"]
mod compare;
#[path = "mcp_director.rs"]
mod director;
#[path = "mcp_health.rs"]
mod health;
#[path = "mcp_history.rs"]
pub(super) mod history;
#[path = "mcp_person_search.rs"]
mod person_search;
#[path = "mcp_portainer.rs"]
mod portainer;
#[path = "mcp_provider.rs"]
mod providers;
#[path = "mcp_release_policy.rs"]
mod release_policy;
#[path = "mcp_releases.rs"]
mod releases;
#[path = "mcp_tmdb_collection.rs"]
mod tmdb_collection;
#[path = "mcp_web.rs"]
mod web;

#[path = "mcp_accept.rs"]
mod accept;
#[path = "mcp_diagnostics.rs"]
pub(super) mod diagnostics;
#[path = "mcp_dispatch.rs"]
mod dispatch;

#[path = "mcp_protocol.rs"]
mod protocol;

/// Signals that the stateless transport has no server event stream.
pub(super) async fn no_stream() -> impl axum::response::IntoResponse {
    use axum::http::header::ALLOW;
    (StatusCode::METHOD_NOT_ALLOWED, [(ALLOW, "POST")])
}

/// Handles only explicitly allowed MCP methods; never dispatches arbitrary HTTP routes.
pub(super) async fn handle(
    State(c): State<Shared>,
    Extension(scopes): Extension<GrantedScopes>,
    Extension(origin): Extension<GrantedOrigin>,
    Extension(credential): Extension<GrantedCredential>,
    headers: axum::http::HeaderMap,
    payload: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> Result<axum::response::Response, ApiError> {
    use axum::response::IntoResponse;
    if !accept::accepts_json(&headers) {
        return Ok(StatusCode::NOT_ACCEPTABLE.into_response());
    }
    let input = match payload {
        Ok(Json(value)) => value,
        Err(axum::extract::rejection::JsonRejection::JsonSyntaxError(_)) => {
            let body = rpc_error(Value::Null, -32700, "JSON invalide");
            return Ok((StatusCode::BAD_REQUEST, body).into_response());
        }
        Err(rejection) => return Ok(rejection.into_response()),
    };
    // Do not process modern per-request messages under legacy semantics.
    let per_request = input["params"]["_meta"]
        .get("io.modelcontextprotocol/protocolVersion")
        .is_some();
    if per_request || (input["method"] != "initialize" && !protocol::accepts_header(&headers)) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Version MCP non prise en charge",
        ));
    }
    let id = input.get("id").cloned().unwrap_or(Value::Null);
    if !input.is_object()
        || input.get("result").is_some()
        || input.get("error").is_some()
        || input["jsonrpc"] != "2.0"
        || input["method"].as_str().is_none_or(str::is_empty)
        || !(id.is_null() || id.is_string() || id.is_i64() || id.is_u64())
    {
        return Ok(rpc_error(Value::Null, -32600, "Requête invalide").into_response());
    }
    let notification = input["method"]
        .as_str()
        .is_some_and(|method| method.starts_with("notifications/"));
    let meta_valid = input["params"].get("_meta").is_none_or(Value::is_object);
    if input.get("id").is_none() {
        // Only MCP notifications are eligible for a response-free acknowledgement.
        // Never allow omitted IDs to bypass tool-call validation and authorization.
        if notification && meta_valid && input.get("params").is_none_or(Value::is_object) {
            return Ok(StatusCode::ACCEPTED.into_response());
        }
        return Ok(rpc_error(Value::Null, -32600, "Notification invalide").into_response());
    }
    if id.is_null() {
        return Ok(rpc_error(id, -32600, "Identifiant requis").into_response());
    }
    if notification {
        return Ok(
            rpc_error(id, -32600, "Notification avec identifiant interdite").into_response(),
        );
    }
    if !meta_valid {
        return Ok(rpc_error(id, -32602, "Métadonnées MCP invalides").into_response());
    }
    if input["method"] == "tools/call" && call_name(&input["params"], true).is_none() {
        return Ok(rpc_error(id, -32602, "Paramètres d'outil invalides").into_response());
    }
    if matches!(input["method"].as_str(), Some("ping" | "tools/list"))
        && input
            .get("params")
            .is_some_and(|params| !params.is_object())
    {
        return Ok(rpc_error(id, -32602, "Paramètres MCP invalides").into_response());
    }
    // The complete scoped registry fits in one page and never issues cursors.
    if input["method"] == "tools/list" && input["params"].get("cursor").is_some() {
        return Ok(rpc_error(id, -32602, "Curseur MCP invalide").into_response());
    }
    if input["method"] == "initialize" {
        return Ok(
            diagnostics::initialize(c, scopes, origin, credential, input, id)
                .await?
                .into_response(),
        );
    }
    Ok(dispatch::dispatch(c, scopes, origin, credential, input, id)
        .await?
        .into_response())
}

#[path = "gateway_rest_tools.rs"]
pub(super) mod rest;

fn call_name(input: &Value, allow_meta: bool) -> Option<&str> {
    let object = input.as_object()?;
    for (key, value) in object {
        match key.as_str() {
            "name" => {}
            "arguments" if value.is_object() => {}
            "_meta" if allow_meta && value.is_object() => {}
            _ => return None,
        }
    }
    input["name"].as_str().filter(|name| !name.is_empty())
}

pub(super) fn effective_tools(scopes: &GrantedScopes, enabled: bool) -> Vec<&'static str> {
    TOOLS
        .iter()
        .filter(|(name, _, _)| enabled && tool_allowed(scopes, name))
        .map(|(name, _, _)| *name)
        .collect()
}

/// Describes the actual inbound transports for this credential, not callable agents.
pub(super) fn transport_capabilities(scopes: &GrantedScopes, enabled: bool) -> Value {
    let allowed = enabled && scopes.0.iter().any(|scope| scope == "mcp");
    let inbound = if allowed {
        json!([
            {
                "kind":"mcp","direction":"inbound","path":"/api/gateway/v1/mcp",
                "protocolVersions":protocol::SUPPORTED,"stateless":true,
                "serverEventStream":false,"toolsDiscovery":true,"toolsCall":true
            },
            {
                "kind":"rest","direction":"inbound","listPath":"/api/gateway/v1/tools",
                "callPath":"/api/gateway/v1/tools/call","toolsDiscovery":true,"toolsCall":true
            }
        ])
    } else {
        json!([])
    };
    json!({
        "role":"toolServer","inbound":inbound,
        "outboundAgents":[],"orchestrationEnabled":false,
        "clientIdentityVerified":false,"permissionSource":"authenticatedKey"
    })
}

fn accepts_tool_arguments(name: &str) -> bool {
    matches!(
        name,
        "vision_requests"
            | "vision_public_advisory"
            | "vision_seerr_options"
            | "vision_propose"
            | "vision_proposal_status"
            | "vision_proposal_list"
            | "vision_operation_confirmation"
            | "vision_portainer"
            | "vision_search_media"
            | "vision_libraries"
            | "vision_quality_inventory"
            | "vision_movie_details"
            | "vision_episode_details"
            | "vision_series_details"
            | "vision_music_search"
            | "vision_music_history"
            | "vision_music_discography"
            | "vision_music_albums"
            | "vision_music_discovery"
            | "vision_wikipedia_search"
            | "vision_wikipedia_read"
            | "vision_wikidata_search"
            | "vision_tmdb_search"
            | "vision_tmdb_person_search"
            | "vision_tvdb_search"
            | "vision_catalog_compare"
            | "vision_unwatched_media"
            | "vision_plex_watch_status"
            | "vision_plex_live_catalogue"
            | "vision_watch_history"
            | "vision_arr_history"
            | "vision_release_search"
            | "vision_arr_profiles"
            | "vision_arr_lookup"
            | "vision_release_policy"
            | "vision_arr_queue"
            | "vision_arr_release_candidates"
    ) || collections::handles(name)
}

fn tool_allowed(scopes: &GrantedScopes, name: &str) -> bool {
    if name == "vision_operation_confirmation" {
        return scopes.0.iter().any(|scope| scope == "mcp")
            && instructions::has_action_scope(&scopes.0);
    }
    TOOLS
        .iter()
        .any(|(tool, scope, _)| *tool == name && scopes.0.iter().any(|s| s == scope))
}

#[cfg(test)]
mod registry_tests {
    use super::*;

    #[test]
    fn discovery_matches_dispatch_for_each_grant_and_revision() {
        for scope in SCOPES {
            let grants = GrantedScopes(vec!["mcp".into(), scope.into()]);
            assert!(effective_tools(&grants, false).is_empty());
            let names = effective_tools(&grants, true);
            for (name, _, _) in TOOLS {
                assert_eq!(names.contains(&name), tool_allowed(&grants, name));
            }
        }
        for revision in protocol::SUPPORTED {
            assert_eq!(protocol::negotiate(&json!(revision)), Some(*revision));
            let params = json!({"name":"vision_status","_meta":{"progressToken":1}});
            assert_eq!(call_name(&params, true), Some("vision_status"));
            assert!(call_name(&params, false).is_none());
        }
        let forged = json!({"name":"vision_status","method":"execute"});
        assert!(call_name(&forged, true).is_none());
        assert!(call_name(&forged, false).is_none());
    }

    #[test]
    fn transport_capabilities_distinguish_inbound_from_outbound() {
        let grants = GrantedScopes(vec!["mcp".into(), "status".into()]);
        let report = transport_capabilities(&grants, true);
        assert_eq!(report["inbound"][0]["kind"], "mcp");
        assert_eq!(
            report["inbound"][0]["protocolVersions"],
            json!(protocol::SUPPORTED)
        );
        assert_eq!(report["inbound"][1]["kind"], "rest");
        assert_eq!(report["outboundAgents"], json!([]));
        assert_eq!(report["orchestrationEnabled"], false);
        assert_eq!(report["clientIdentityVerified"], false);
        for report in [
            transport_capabilities(&grants, false),
            transport_capabilities(&GrantedScopes(vec!["status".into()]), true),
        ] {
            assert_eq!(report["inbound"], json!([]));
        }
    }

    #[test]
    fn registry_has_unique_names_and_object_schemas() {
        let mut names = std::collections::HashSet::new();
        for (name, _, _) in TOOLS {
            assert!(names.insert(name));
            assert!((1..=128).contains(&name.len()));
            assert!(name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b)));
            let input = schema(name);
            assert_eq!(input["type"], "object");
            assert!(input["properties"].is_object());
        }
    }

    #[test]
    fn personal_history_requires_explicit_permission() {
        let playback = GrantedScopes(vec!["playback".into()]);
        let personal = GrantedScopes(vec!["personal_history".into()]);
        assert!(tool_allowed(&playback, "vision_playback"));
        assert!(!tool_allowed(&playback, "vision_watch_history"));
        assert!(tool_allowed(&personal, "vision_watch_history"));
        assert!(!tool_allowed(&personal, "vision_playback"));
        let global = GrantedScopes(vec!["global_history".into()]);
        let name = "vision_unwatched_media";
        assert!(tool_allowed(&global, name));
        assert!(!tool_allowed(&personal, name));
        assert!(!tool_allowed(&playback, name));
        assert!(!tool_allowed(&global, "vision_watch_history"));
        let current = "vision_plex_watch_status";
        assert!(tool_allowed(&personal, current));
        assert!(!tool_allowed(&global, current));
        assert!(!tool_allowed(&playback, current));
        assert!(accepts_tool_arguments(current));
    }

    #[test]
    fn seerr_options_require_the_explicit_delegation_grant() {
        let read = GrantedScopes(vec!["mcp".into(), "requests".into()]);
        let delegated = GrantedScopes(vec!["mcp".into(), "execute_seerr_request".into()]);
        assert!(!tool_allowed(&read, "vision_seerr_options"));
        assert!(tool_allowed(&delegated, "vision_seerr_options"));
    }

    #[test]
    fn registry_denies_unknown_tools_and_ungranted_scopes() {
        let scopes = GrantedScopes(vec!["status".into()]);
        assert!(tool_allowed(&scopes, "vision_status"));
        assert!(!tool_allowed(&scopes, "vision_propose"));
        assert!(!tool_allowed(&scopes, "vision_watch_history"));
        assert!(!tool_allowed(&scopes, "unknown_tool"));
        assert!(!tool_allowed(&GrantedScopes(vec![]), "vision_status"));
    }
}
