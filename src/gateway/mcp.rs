//! Optional stateless JSON-RPC MCP transport, sharing Gateway authorization.
use super::{
    auth::{GrantedOrigin, GrantedScopes},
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
#[path = "mcp_arr_history.rs"]
mod arr_history;
#[path = "mcp_arr_profiles.rs"]
mod arr_profiles;
#[path = "mcp_collections.rs"]
mod collections;
#[path = "mcp_compare.rs"]
mod compare;
#[path = "mcp_director.rs"]
mod director;
#[path = "mcp_health.rs"]
mod health;
#[path = "mcp_history.rs"]
mod history;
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

const PROTOCOL: &str = "2025-03-26";
/// Handles only explicitly allowed MCP methods; never dispatches arbitrary HTTP routes.
pub(super) async fn handle(
    State(c): State<Shared>,
    Extension(scopes): Extension<GrantedScopes>,
    Extension(origin): Extension<GrantedOrigin>,
    headers: axum::http::HeaderMap,
    Json(input): Json<Value>,
) -> Result<axum::response::Response, ApiError> {
    use axum::response::IntoResponse;
    if !c.gateway.settings.read().await.mcp_enabled {
        return Err(error(StatusCode::NOT_FOUND, "MCP désactivé"));
    }
    // Native clients have no browser Origin or Referer; reject browser contexts.
    if headers.contains_key(axum::http::header::ORIGIN)
        || headers.contains_key(axum::http::header::REFERER)
    {
        return Err(error(StatusCode::FORBIDDEN, "Origine MCP interdite"));
    }
    let id = input.get("id").cloned().unwrap_or(Value::Null);
    let allowed = |scope: &str| scopes.0.iter().any(|value| value == scope);
    if !input.is_object()
        || input["jsonrpc"] != "2.0"
        || !input["method"].is_string()
        || !(id.is_null() || id.is_string() || id.is_number())
    {
        return Ok(rpc_error(Value::Null, -32600, "Requête invalide").into_response());
    }
    if input.get("id").is_none() {
        // Only MCP notifications are eligible for a response-free acknowledgement.
        // Never allow omitted IDs to bypass tool-call validation and authorization.
        if input["method"] == "notifications/initialized"
            && input.get("params").is_none_or(Value::is_object)
        {
            return Ok(StatusCode::ACCEPTED.into_response());
        }
        return Ok(rpc_error(Value::Null, -32600, "Notification invalide").into_response());
    }
    if id.is_null() {
        return Ok(rpc_error(id, -32600, "Identifiant requis").into_response());
    }
    if input["method"] == "notifications/initialized" {
        return Ok(
            rpc_error(id, -32600, "Notification avec identifiant interdite").into_response(),
        );
    }
    if input["method"] == "tools/call"
        && (!input["params"].is_object() || !input["params"]["name"].is_string())
    {
        return Ok(rpc_error(id, -32602, "Paramètres d'outil invalides").into_response());
    }
    if matches!(input["method"].as_str(), Some("ping" | "tools/list"))
        && input
            .get("params")
            .is_some_and(|params| !params.is_object())
    {
        return Ok(rpc_error(id, -32602, "Paramètres MCP invalides").into_response());
    }
    let result = match input["method"].as_str() {
        Some("initialize") => {
            let params = &input["params"];
            if !params["protocolVersion"].is_string()
                || !params["capabilities"].is_object()
                || !params["clientInfo"]["name"].is_string()
                || !params["clientInfo"]["version"].is_string()
            {
                return Ok(rpc_error(id, -32602, "Initialisation invalide").into_response());
            }
            if params["protocolVersion"] != PROTOCOL {
                return Ok(rpc_error(id, -32602, "Version MCP non prise en charge").into_response());
            }
            json!({"protocolVersion":PROTOCOL,"capabilities":{"tools":{}},
                "serverInfo":{"name":"Vision","version":env!("CARGO_PKG_VERSION")}})
        }
        Some("ping") => json!({}),
        Some("tools/list") => json!({"tools":TOOLS.iter().filter(|(_,scope,_)|allowed(scope))
            .map(|(name,_,description)|json!({"name":name,"description":description,"inputSchema":schema(name)}))
            .collect::<Vec<_>>()}),
        Some("tools/call") => {
            let name = input["params"]["name"].as_str().unwrap_or_default();
            if !TOOLS
                .iter()
                .any(|(tool, scope, _)| *tool == name && allowed(scope))
            {
                return Ok(rpc_error(id, -32602, "Outil indisponible ou interdit").into_response());
            }
            let args = input["params"]
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            if !args.is_object() {
                return Ok(rpc_error(id, -32602, "Arguments d'outil invalides").into_response());
            }
            if !matches!(
                name,
                "vision_propose"
                    | "vision_proposal_status"
                    | "vision_proposal_list"
                    | "vision_portainer"
                    | "vision_search_media"
                    | "vision_movie_details"
                    | "vision_episode_details"
                    | "vision_series_details"
                    | "vision_music_search"
                    | "vision_music_discovery"
                    | "vision_wikipedia_search"
                    | "vision_wikipedia_read"
                    | "vision_wikidata_search"
                    | "vision_tmdb_search"
                    | "vision_tmdb_person_search"
                    | "vision_tvdb_search"
                    | "vision_catalog_compare"
                    | "vision_collection_audit"
                    | "vision_tmdb_collection"
                    | "vision_tmdb_director"
                    | "vision_watch_history"
                    | "vision_arr_history"
                    | "vision_release_search"
                    | "vision_arr_profiles"
                    | "vision_release_policy"
                    | "vision_arr_release_candidates"
            ) && !args.as_object().is_some_and(|obj| obj.is_empty())
            {
                return Ok(rpc_error(id, -32602, "Arguments invalides").into_response());
            }
            let output = match name {
                "vision_music_discovery" => {
                    let Some(args) = media::music_query(args) else {
                        return Ok(rpc_error(id, -32602, "Invalid music arguments").into_response());
                    };
                    media::music_discovery(c, args).await
                }
                "vision_series_details" => {
                    let Ok(args) = serde_json::from_value::<media::SeriesArgs>(args) else {
                        return Ok(
                            rpc_error(id, -32602, "Invalid series arguments").into_response()
                        );
                    };
                    if args.series_id == 0 {
                        return Ok(rpc_error(id, -32602, "Invalid series ID").into_response());
                    }
                    media::series_details(c, args).await
                }
                "vision_episode_details" => {
                    let Ok(args) = serde_json::from_value::<media::EpisodeArgs>(args) else {
                        return Ok(
                            rpc_error(id, -32602, "Invalid episode arguments").into_response()
                        );
                    };
                    if args.series_id == 0 || args.episode_id == 0 {
                        return Ok(rpc_error(id, -32602, "Invalid episode ID").into_response());
                    }
                    media::episode_details(c, args).await
                }
                "vision_movie_details" => {
                    let Ok(args) = serde_json::from_value::<media::MovieArgs>(args) else {
                        return Ok(rpc_error(id, -32602, "Invalid movie arguments").into_response());
                    };
                    if args.id == 0 {
                        return Ok(rpc_error(id, -32602, "Invalid movie ID").into_response());
                    }
                    media::movie_details(c, args.id).await
                }
                "vision_search_media" | "vision_music_search" => {
                    let Ok(args) = serde_json::from_value::<media_search::SearchArgs>(args) else {
                        return Ok(
                            rpc_error(id, -32602, "Invalid search arguments").into_response()
                        );
                    };
                    if !args.valid(name == "vision_music_search") {
                        return Ok(rpc_error(id, -32602, "Invalid search query").into_response());
                    }
                    if name == "vision_music_search" {
                        let outcome = tokio::time::timeout(
                            std::time::Duration::from_secs(12),
                            crate::app::lidarr::gateway_artist_search(c, args.query.trim()),
                        )
                        .await;
                        outcome
                            .ok()
                            .and_then(Result::ok)
                            .unwrap_or_else(|| json!({"availability":"unavailable","matches":[]}))
                    } else {
                        media_search::search_media(c, args).await
                    }
                }
                "vision_wikipedia_search" => {
                    let Some(args) = web::search_args(args) else {
                        return Ok(
                            rpc_error(id, -32602, "Invalid Wikipedia search").into_response()
                        );
                    };
                    web::wikipedia_search(c, args).await
                }
                "vision_wikidata_search" => {
                    let Some(args) = web::search_args(args) else {
                        return Ok(rpc_error(id, -32602, "Invalid Wikidata search").into_response());
                    };
                    web::wikidata_search(c, args).await
                }
                "vision_wikipedia_read" => {
                    let Some(args) = web::read_args(args) else {
                        return Ok(
                            rpc_error(id, -32602, "Invalid Wikipedia article").into_response()
                        );
                    };
                    web::wikipedia_read(c, args).await
                }
                "vision_tmdb_search" | "vision_tmdb_person_search" => {
                    let Some(args) = web::search_args(args) else {
                        return Ok(rpc_error(id, -32602, "Invalid TMDb search").into_response());
                    };
                    if name == "vision_tmdb_search" {
                        providers::tmdb_search(c, args).await
                    } else {
                        person_search::search(c, args).await
                    }
                }
                "vision_tvdb_search" => {
                    let Some(args) = providers::tvdb_args(args) else {
                        return Ok(rpc_error(id, -32602, "Invalid TheTVDB search").into_response());
                    };
                    providers::tvdb_search(c, args).await
                }
                "vision_tmdb_collection" | "vision_tmdb_director" | "vision_collection_audit" => {
                    let Ok(result) = collections::dispatch(c, name, args).await else {
                        return Ok(
                            rpc_error(id, -32602, "Invalid collection arguments").into_response()
                        );
                    };
                    result
                }
                "vision_catalog_compare" => {
                    let Some(args) = compare::parse(args) else {
                        return Ok(
                            rpc_error(id, -32602, "Invalid catalog comparison").into_response()
                        );
                    };
                    compare::catalog_compare(c, args).await
                }
                "vision_arr_release_candidates" => {
                    let Some(args) = arr_candidates::parse(args) else {
                        return Ok(
                            rpc_error(id, -32602, "Invalid ARR release candidate request")
                                .into_response(),
                        );
                    };
                    arr_candidates::read_candidates(c, args).await
                }
                "vision_release_policy" => {
                    let Some(args) = release_policy::parse(args) else {
                        return Ok(
                            rpc_error(id, -32602, "Invalid release policy request").into_response()
                        );
                    };
                    release_policy::assess(c, args).await
                }
                "vision_arr_profiles" => {
                    let Some(args) = arr_profiles::parse(args) else {
                        return Ok(
                            rpc_error(id, -32602, "Invalid ARR profiles request").into_response()
                        );
                    };
                    arr_profiles::read_profiles(c, args).await
                }
                "vision_release_search" => {
                    let Some(args) = releases::parse(args) else {
                        return Ok(rpc_error(id, -32602, "Invalid release search").into_response());
                    };
                    releases::search(c, args).await
                }
                "vision_arr_history" => {
                    let Some(args) = arr_history::parse(args) else {
                        return Ok(
                            rpc_error(id, -32602, "Invalid ARR history arguments").into_response()
                        );
                    };
                    arr_history::read_history(c, args).await
                }
                "vision_watch_history" => {
                    let Some(args) = history::parse(args) else {
                        return Ok(
                            rpc_error(id, -32602, "Invalid history arguments").into_response()
                        );
                    };
                    history::read_history(c, args).await
                }
                "vision_media_doctor" => insights::media_doctor(c).await,
                "vision_discovery" => insights::discovery(c).await,
                "vision_activity" => context::activity(State(c)).await.0,
                "vision_downloads" => context::downloads(State(c)).await.0,
                "vision_trends" => context::trends(State(c)).await.0,
                "vision_playback" => extended::playback(State(c)).await.0,
                "vision_storage" => extended::storage(State(c)).await.0,
                "vision_tdarr" => extended::tdarr(State(c)).await.0,
                "vision_requests" => extended::requests(State(c)).await.0,
                "vision_objectives" => extended::objectives(State(c)).await.0,
                "vision_status" => context::status().await.0,
                "vision_integrations" => context::integrations(State(c)).await.0,
                "vision_integration_health" => health::inspect(c).await,
                "vision_libraries" => context::libraries(State(c)).await.0,
                "vision_analysis" => context::intelligence(State(c)).await.0,
                "vision_portainer" => match portainer::inspect(&c, args).await {
                    Ok(data) => data,
                    Err(()) => {
                        return Ok(
                            rpc_error(id, -32602, "Arguments Portainer invalides").into_response()
                        )
                    }
                },
                "vision_context" => {
                    assessment::context(
                        State(c),
                        Extension(scopes),
                        Query(assessment::ContextQuery { detail: None }),
                    )
                    .await?
                    .0
                }
                "vision_proposal_status" => proposal_status::read(c, origin, args).await,
                "vision_proposal_list" => proposal_status::list(c, origin, args).await,
                "vision_propose" => {
                    let Ok(proposal) = serde_json::from_value::<proposal::ProposalInput>(args)
                    else {
                        return Ok(rpc_error(id, -32602, "Proposition invalide").into_response());
                    };
                    match approvals::propose(State(c), Extension(origin), Json(proposal)).await {
                        Ok(response) => response.0,
                        Err(_) => {
                            let result = json!({"content":[{"type":"text",
                                "text":"Proposition refusée ou indisponible"}],"isError":true});
                            return Ok(Json(json!({"jsonrpc":"2.0","id":id,"result":result}))
                                .into_response());
                        }
                    }
                }
                _ => return Ok(rpc_error(id, -32601, "Outil inconnu").into_response()),
            };
            json!({"content":[{"type":"text","text":output.to_string()}],"isError":false})
        }
        _ => return Ok(rpc_error(id, -32601, "Méthode inconnue").into_response()),
    };
    Ok(Json(json!({"jsonrpc":"2.0","id":id,"result":result})).into_response())
}
