//! Shared tool dispatch, independent of transport validation.
use super::*;

pub(super) async fn dispatch(
    c: Shared,
    scopes: GrantedScopes,
    origin: GrantedOrigin,
    key: GrantedCredential,
    input: Value,
    id: Value,
) -> Result<Json<Value>, ApiError> {
    let tool = if input["method"] == "tools/call" {
        input["params"]["name"]
            .as_str()
            .filter(|name| tool_allowed(&scopes, name))
            .map(str::to_owned)
    } else {
        None
    };
    let start = std::time::Instant::now();
    let mut outcome = metrics::Measurement::default();
    let actor = origin.clone();
    let rpc = dispatch_inner(c.clone(), scopes, actor, key, input, id, &mut outcome);
    let result = rpc.await.map_err(diagnostics::provider_error);
    if let Some(tool) = tool {
        let elapsed = start.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
        let (failed, bytes) = match &result {
            Ok(Json(value)) => (
                value.get("error").is_some() || value["result"]["isError"] == true,
                value
                    .pointer("/result/content/0/text")
                    .and_then(Value::as_str)
                    .map_or(0, str::len),
            ),
            Err(_) => (true, 0),
        };
        if failed {
            outcome = metrics::Outcome::Error.into();
        }
        c.gateway
            .metrics
            .lock()
            .await
            .record(origin.0, tool, elapsed, bytes, outcome);
    }
    result
}

async fn dispatch_inner(
    c: Shared,
    scopes: GrantedScopes,
    origin: GrantedOrigin,
    credential: GrantedCredential,
    input: Value,
    id: Value,
    outcome: &mut metrics::Measurement,
) -> Result<Json<Value>, ApiError> {
    let result = match input["method"].as_str() {
        Some("initialize") => {
            let params = &input["params"];
            let Some(version) = protocol::negotiate(&params["protocolVersion"]) else {
                return Ok(rpc_error(id, -32602, "Version MCP invalide"));
            };
            let client = &params["clientInfo"];
            if !params["capabilities"].is_object() || !protocol::valid_client(client) {
                return Ok(rpc_error(id, -32602, "Initialisation invalide"));
            }
            json!({"protocolVersion":version,"capabilities":{"tools":{}},
                "serverInfo":{"name":"Vision","version":env!("CARGO_PKG_VERSION")},
                "instructions":crate::gateway::instructions::guidance(&c, &scopes.0).await?})
        }
        Some("ping") => json!({}),
        Some("tools/list") => {
            json!({"tools":TOOLS.iter().filter(|(name,_,_)|tool_allowed(&scopes, name))
            .map(|(name,_,description)|json!({"name":name,"description":description,"inputSchema":schema(name)}))
            .collect::<Vec<_>>()})
        }
        Some("tools/call") => {
            let name = input["params"]["name"].as_str().unwrap_or_default();
            if !tool_allowed(&scopes, name) {
                return Ok(rpc_error(id, -32602, "Outil indisponible ou interdit"));
            }
            let args = input["params"]
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            if !args.is_object() {
                return Ok(rpc_error(id, -32602, "Arguments d'outil invalides"));
            }
            if !accepts_tool_arguments(name) && !args.as_object().is_some_and(|obj| obj.is_empty())
            {
                return Ok(rpc_error(id, -32602, "Arguments invalides"));
            }
            let output = match name {
                "vision_public_advisory" => {
                    agents::advisory::delegate(&c, &origin, &credential, args).await?
                }
                "vision_get_instructions" => {
                    json!({"instructions":crate::gateway::instructions::guidance(&c, &scopes.0).await?})
                }
                "vision_music_history" => {
                    let libraries = tool_allowed(&scopes, "vision_music_albums");
                    let Some(page) = history::music::read(c, args, libraries).await else {
                        return Ok(rpc_error(id, -32602, "Historique musical indisponible"));
                    };
                    page
                }
                "vision_music_discography" => {
                    use crate::app::lidarr::albums::discography;
                    let Some(page) = discography::read(c, args).await else {
                        return Ok(rpc_error(id, -32602, "Discographie invalide"));
                    };
                    page
                }
                "vision_music_albums" => {
                    let Some(page) = crate::app::lidarr::albums::read(c, args).await else {
                        return Ok(rpc_error(id, -32602, "Paramètres d’albums invalides"));
                    };
                    page
                }
                "vision_music_discovery" => {
                    let Some(args) = media::music_query(args) else {
                        return Ok(rpc_error(id, -32602, "Invalid music arguments"));
                    };
                    media::music_discovery(c, args).await
                }
                "vision_series_details" => {
                    let Ok(args) = serde_json::from_value::<media::SeriesArgs>(args) else {
                        return Ok(rpc_error(id, -32602, "Invalid series arguments"));
                    };
                    if args.series_id == 0 {
                        return Ok(rpc_error(id, -32602, "Invalid series ID"));
                    }
                    media::series_details(c, args).await
                }
                "vision_episode_details" => {
                    let Ok(args) = serde_json::from_value::<media::EpisodeArgs>(args) else {
                        return Ok(rpc_error(id, -32602, "Invalid episode arguments"));
                    };
                    if args.series_id == 0 || args.episode_id == 0 {
                        return Ok(rpc_error(id, -32602, "Invalid episode ID"));
                    }
                    media::episode_details(c, args).await
                }
                "vision_quality_inventory" => {
                    let Some(page) = media::inventory::run(c, args).await else {
                        return Ok(rpc_error(id, -32602, "Filtres de qualité invalides"));
                    };
                    page
                }
                "vision_movie_details" => {
                    let Ok(args) = serde_json::from_value::<media::MovieArgs>(args) else {
                        return Ok(rpc_error(id, -32602, "Invalid movie arguments"));
                    };
                    if args.id == 0 {
                        return Ok(rpc_error(id, -32602, "Invalid movie ID"));
                    }
                    media::movie_details(c, args.id).await
                }
                "vision_search_media" | "vision_music_search" => {
                    let Ok(args) = serde_json::from_value::<media_search::SearchArgs>(args) else {
                        return Ok(rpc_error(id, -32602, "Invalid search arguments"));
                    };
                    if !args.valid(name == "vision_music_search") {
                        return Ok(rpc_error(id, -32602, "Invalid search query"));
                    }
                    if args.search_seerr && !tool_allowed(&scopes, "vision_requests") {
                        return Ok(rpc_error(id, -32602, "Seerr permission required"));
                    }
                    if name == "vision_music_search" {
                        let outcome = tokio::time::timeout(
                            std::time::Duration::from_secs(12),
                            crate::app::lidarr::gateway_artist_search(
                                c,
                                args.query.trim(),
                                args.offset,
                            ),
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
                        return Ok(rpc_error(id, -32602, "Invalid Wikipedia search"));
                    };
                    web::wikipedia_search(c, args).await
                }
                "vision_wikidata_search" => {
                    let Some(args) = web::search_args(args) else {
                        return Ok(rpc_error(id, -32602, "Invalid Wikidata search"));
                    };
                    web::wikidata_search(c, args).await
                }
                "vision_wikipedia_read" => {
                    let Some(args) = web::read_args(args) else {
                        return Ok(rpc_error(id, -32602, "Invalid Wikipedia article"));
                    };
                    web::wikipedia_read(c, args).await
                }
                "vision_tmdb_search" | "vision_tmdb_person_search" => {
                    let Some(args) = web::search_args(args) else {
                        return Ok(rpc_error(id, -32602, "Invalid TMDb search"));
                    };
                    if name == "vision_tmdb_search" {
                        providers::tmdb_search(c, args).await
                    } else {
                        person_search::search(c, args).await
                    }
                }
                "vision_tvdb_search" => {
                    let Some(args) = providers::tvdb_args(args) else {
                        return Ok(rpc_error(id, -32602, "Invalid TheTVDB search"));
                    };
                    providers::tvdb_search(c, args).await
                }
                tool if collections::handles(tool) => {
                    let Ok(result) = collections::dispatch(c, name, args).await else {
                        return Ok(rpc_error(id, -32602, "Invalid collection arguments"));
                    };
                    result
                }
                "vision_catalog_compare" => {
                    let Some(args) = compare::parse(args) else {
                        return Ok(rpc_error(id, -32602, "Invalid catalog comparison"));
                    };
                    compare::catalog_compare(c, args).await
                }
                "vision_arr_queue" => {
                    let Some(args) = arr_candidates::parse(args) else {
                        return Ok(rpc_error(id, -32602, "Invalid ARR queue target"));
                    };
                    arr_candidates::read_queue(c, args).await
                }
                "vision_arr_release_candidates" => {
                    let Some((args, choice)) = arr_candidates::parse_selection(args) else {
                        return Ok(rpc_error(
                            id,
                            -32602,
                            "Invalid ARR release candidate request",
                        ));
                    };
                    arr_candidates::read_candidates(c, args, origin, choice).await
                }
                "vision_release_policy" => {
                    let Some(args) = release_policy::parse(args) else {
                        return Ok(rpc_error(id, -32602, "Invalid release policy request"));
                    };
                    release_policy::assess(c, args).await
                }
                "vision_arr_lookup" => {
                    let Some(args) = arr_lookup::parse(args) else {
                        return Ok(rpc_error(id, -32602, "Invalid ARR lookup request"));
                    };
                    arr_lookup::read(c, args).await
                }
                "vision_arr_profiles" => {
                    let Some(args) = arr_profiles::parse(args) else {
                        return Ok(rpc_error(id, -32602, "Invalid ARR profiles request"));
                    };
                    arr_profiles::read_profiles(c, args).await
                }
                "vision_release_search" => {
                    let Some(args) = releases::parse(args) else {
                        return Ok(rpc_error(id, -32602, "Invalid release search"));
                    };
                    releases::search(c, args).await
                }
                "vision_arr_history" => {
                    let Some(args) = arr_history::parse(args) else {
                        return Ok(rpc_error(id, -32602, "Invalid ARR history arguments"));
                    };
                    arr_history::read_history(c, args).await
                }
                "vision_unwatched_media" => {
                    let personal = tool_allowed(&scopes, "vision_watch_history");
                    let Some(page) = crate::plex::global::indexed(c, args, personal).await else {
                        return Ok(rpc_error(id, -32602, "Invalid playback scope or arguments"));
                    };
                    page
                }
                "vision_plex_live_catalogue" => {
                    let Some(page) = crate::plex::live_catalogue::run(&c, args).await else {
                        return Ok(rpc_error(id, -32602, "Invalid Plex catalogue arguments"));
                    };
                    page
                }
                "vision_plex_watch_status" => {
                    let Some(page) = crate::plex::watch_index_tool(c, args).await else {
                        return Ok(rpc_error(id, -32602, "Invalid watch status arguments"));
                    };
                    page
                }
                "vision_watch_history" => {
                    let Some(mut args) = history::parse(args) else {
                        return Ok(rpc_error(id, -32602, "Invalid history arguments"));
                    };
                    if args.recommend && !tool_allowed(&scopes, "vision_requests") {
                        return Ok(rpc_error(id, -32602, "Seerr permission required"));
                    }
                    args.permissions(&scopes);
                    let needs_library = args.recommend || args.enrich || args.series_id.is_some();
                    if needs_library && !args.libraries {
                        return Ok(rpc_error(id, -32602, "Library permission required"));
                    }
                    history::read_history(c, args).await
                }
                "vision_media_doctor" => insights::media_doctor(c).await,
                "vision_discovery" => insights::discovery(c, &scopes).await,
                "vision_memory" => memory::read(&c).await?,
                "vision_activity" => context::activity(State(c)).await.0,
                "vision_downloads" => context::downloads(State(c)).await.0,
                "vision_trends" => context::trends(State(c)).await.0,
                "vision_playback" => extended::playback(State(c)).await.0,
                "vision_storage" => extended::storage(State(c)).await.0,
                "vision_tdarr" => extended::tdarr(State(c)).await.0,
                "vision_seerr_options" => {
                    crate::gateway::seerr_options::read(&c, &credential, args).await?
                }
                "vision_requests" => {
                    let Some(page) = extended::request_page(&args) else {
                        return Ok(rpc_error(id, -32602, "Page Seerr invalide"));
                    };
                    extended::requests_page(c, page).await
                }
                "vision_objectives" => extended::objectives(State(c)).await.0,
                "vision_status" => context::status().await.0,
                "vision_gotify" => crate::gotify::gateway_delivery(c).await,
                "vision_integrations" => context::integrations(State(c)).await.0,
                "vision_integration_health" => health::inspect(c).await,
                "vision_libraries" => {
                    if args.as_object().is_some_and(|obj| obj.is_empty()) {
                        context::libraries(State(c)).await.0
                    } else {
                        let Some(page) = crate::quven::inventory::gateway_read(&c, args).await
                        else {
                            return Ok(rpc_error(id, -32602, "Arguments Quven invalides"));
                        };
                        page
                    }
                }
                "vision_analysis" => context::intelligence(State(c)).await.0,
                "vision_portainer" => match portainer::inspect(&c, args).await {
                    Ok(data) => data,
                    Err(()) => return Ok(rpc_error(id, -32602, "Arguments Portainer invalides")),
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
                "vision_operation_confirmation" => {
                    operation_confirmation::handle(&c, &origin, &credential, args).await?
                }
                "vision_proposal_status" => proposal_status::read(c, origin, args).await,
                "vision_proposal_list" => proposal_status::list(c, origin, args).await,
                "vision_propose" => {
                    let Ok(proposal) = serde_json::from_value::<proposal::ProposalInput>(args)
                    else {
                        return Ok(rpc_error(id, -32602, "Proposition invalide"));
                    };
                    match approvals::propose(State(c), Extension(origin), Json(proposal)).await {
                        Ok(response) => response.0,
                        Err(_) => {
                            let result = json!({"content":[{"type":"text",
                                "text":"Proposition refusée ou indisponible"}],"isError":true});
                            return Ok(Json(json!({"jsonrpc":"2.0","id":id,"result":result})));
                        }
                    }
                }
                _ => return Ok(rpc_error(id, -32601, "Outil inconnu")),
            };
            *outcome = metrics::Measurement::from_output(&output);
            json!({"content":[{"type":"text","text":output.to_string()}],"isError":false})
        }
        _ => return Ok(rpc_error(id, -32601, "Méthode inconnue")),
    };
    Ok(Json(json!({"jsonrpc":"2.0","id":id,"result":result})))
}
