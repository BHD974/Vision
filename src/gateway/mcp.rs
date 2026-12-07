//! Optional stateless JSON-RPC MCP transport, sharing Gateway authorization.
use super::{
    auth::{GrantedOrigin, GrantedScopes},
    *,
};
use axum::{extract::Query, Extension};

const PROTOCOL: &str = "2025-03-26";
const TOOLS: [(&str, &str, &str); 7] = [
    ("vision_status", "status", "Version et état de Vision"),
    (
        "vision_integrations",
        "integrations",
        "Intégrations configurées",
    ),
    ("vision_libraries", "libraries", "Résumé des bibliothèques"),
    ("vision_analysis", "intelligence", "Analyse Vision"),
    (
        "vision_portainer",
        "portainer",
        "Lister les environnements Docker ou lire les conteneurs d’un environnement",
    ),
    ("vision_context", "context", "Contexte et recommandations"),
    (
        "vision_propose",
        "propose",
        "Soumettre une proposition sans exécution",
    ),
];

fn rpc_error(id: Value, code: i32, message: &str) -> Json<Value> {
    Json(json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}}))
}

fn schema(name: &str) -> Value {
    if name == "vision_propose" {
        json!({"type":"object","additionalProperties":false,
            "required":["kind","title","justification","consequences"],
            "properties":{"kind":{"type":"string","enum":["film_add","seerr_request","lidarr_artist","quality_review","storage_review","portainer_restart"]},
            "title":{"type":"string","maxLength":180},"justification":{"type":"string","maxLength":1000},
            "consequences":{"type":"string","maxLength":1000}}})
    } else if name == "vision_portainer" {
        json!({"type":"object","additionalProperties":false,
            "properties":{"environment":{"type":"integer","minimum":1}}})
    } else {
        json!({"type":"object","additionalProperties":false,"properties":{}})
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PortainerArgs {
    environment: Option<u64>,
}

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
    // Native clients do not need a browser Origin. Reject browser requests.
    if headers.contains_key(axum::http::header::ORIGIN) {
        return Err(error(StatusCode::FORBIDDEN, "Origine MCP interdite"));
    }
    let id = input.get("id").cloned().unwrap_or(Value::Null);
    let allowed = |scope: &str| scopes.0.iter().any(|value| value == scope);
    if input["jsonrpc"] != "2.0"
        || !input["method"].is_string()
        || !(id.is_null() || id.is_string() || id.is_number())
    {
        return Ok(rpc_error(Value::Null, -32600, "Requête invalide").into_response());
    }
    if input.get("id").is_none() {
        return Ok(StatusCode::ACCEPTED.into_response());
    }
    if id.is_null() {
        return Ok(rpc_error(id, -32600, "Identifiant requis").into_response());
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
            if !matches!(name, "vision_propose" | "vision_portainer")
                && !args.as_object().is_some_and(|obj| obj.is_empty())
            {
                return Ok(rpc_error(id, -32602, "Arguments invalides").into_response());
            }
            let output = match name {
                "vision_status" => context::status().await.0,
                "vision_integrations" => context::integrations(State(c)).await.0,
                "vision_libraries" => context::libraries(State(c)).await.0,
                "vision_analysis" => context::intelligence(State(c)).await.0,
                "vision_portainer" => {
                    let Ok(args) = serde_json::from_value::<PortainerArgs>(args) else {
                        return Ok(
                            rpc_error(id, -32602, "Arguments Portainer invalides").into_response()
                        );
                    };
                    if args.environment == Some(0) {
                        return Ok(rpc_error(id, -32602, "Environnement Portainer invalide")
                            .into_response());
                    }
                    match crate::app::diagnostics::portainer::inventory(&c, args.environment).await
                    {
                        Ok(data) => data,
                        Err(_) => {
                            let result = json!({"content":[{"type":"text",
                                "text":"Inventaire Portainer indisponible"}],"isError":true});
                            return Ok(Json(json!({"jsonrpc":"2.0","id":id,"result":result}))
                                .into_response());
                        }
                    }
                }
                "vision_context" => {
                    assessment::context(
                        State(c),
                        Extension(scopes),
                        Query(assessment::ContextQuery { detail: None }),
                    )
                    .await?
                    .0
                }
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
