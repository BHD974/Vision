use crate::Shared;
use axum::{extract::State, Json};
use serde_json::{json, Value};

const EXPECTED_TOOLS: [&str; 5] = [
    "search_titles",
    "get_title",
    "recently_watched",
    "continue_watching",
    "get_watchlist",
];

fn item(check: &str, status: &str, detail: &str) -> Value {
    json!({"check":check,"status":status,"explanation":detail})
}

fn summarize_mcp(settings: &Value) -> Vec<Value> {
    let configured = settings["configured"] == true;
    let enabled = settings["enabled"] == true;
    let names = settings["tools"].as_array();
    let matches = names.is_some_and(|tools| {
        tools.len() == EXPECTED_TOOLS.len()
            && EXPECTED_TOOLS
                .iter()
                .all(|expected| tools.iter().any(|tool| tool.as_str() == Some(expected)))
    });
    vec![
        item(
            "Quven MCP configuration",
            if !configured { "SKIP" } else if enabled { "PASS" } else { "WARN" },
            "Statut de la configuration enregistree ; ne valide pas le serveur distant.",
        ),
        item(
            "Quven MCP discovery cache",
            if !enabled { "SKIP" } else if matches { "PASS" } else { "WARN" },
            "Catalogue de cinq outils autorises sauvegarde ; aucune execution ni nouvelle connexion.",
        ),
        item(
            "Quven MCP Jarvis execution",
            "SKIP",
            "Jarvis n'est pas teste. Vision n'execute aucun outil MCP.",
        ),
    ]
}

fn summarize_gateway(settings: &Value, capabilities: &Value) -> Vec<Value> {
    let available =
        capabilities["actions"]["execute"] == false && capabilities["actions"]["preview"] == true;
    let scopes = capabilities["scopes"].as_array();
    let configured_scopes = settings["scopes"].as_array();
    let scopes_match = scopes.is_some_and(|list| {
        !list.is_empty()
            && list
                .iter()
                .all(|scope| configured_scopes.is_some_and(|saved| saved.contains(scope)))
    });
    vec![
        item(
            "Jarvis Gateway action safety",
            if available { "PASS" } else { "FAIL" },
            "Les actions sont limitees aux apercus et ne peuvent pas etre executees.",
        ),
        item(
            "Jarvis Gateway scopes",
            if scopes_match { "PASS" } else { "WARN" },
            "Coherence des permissions annoncees par la passerelle.",
        ),
        item(
            "Jarvis Gateway integration",
            "SKIP",
            "Aucune session Jarvis externe n'a ete ouverte.",
        ),
    ]
}

/// Projects existing safe service statuses without revealing URLs or keys.
pub(super) fn project(mcp: &Value, settings: &Value, capabilities: &Value) -> Value {
    let mut checks = summarize_mcp(mcp);
    checks.extend(summarize_gateway(settings, capabilities));
    checks.push(item(
        "Human Approval Center live workflow",
        "SKIP",
        "Aucune proposition reelle ne sera creee ou approuvee par le diagnostic.",
    ));
    json!({
        "schemaVersion":1,
        "mode":"read-only",
        "component":"Gateway and Quven MCP",
        "checks":checks,
        "mcp":{"configured":mcp["configured"]==true,"enabled":mcp["enabled"]==true,
            "cachedTools":mcp["tools"].as_array().map_or(0, Vec::len)},
        "gateway":{"enabled":settings["enabled"]==true,
            "mcpEnabled":settings["mcpEnabled"]==true},
        "notes":"Ce diagnostic examine la configuration enregistree, pas une connexion Jarvis."
    })
}

/// Inspects the saved MCP discovery, Gateway permissions and approval safety.
pub(crate) async fn run(State(config): State<Shared>) -> Json<Value> {
    let mcp = crate::quven::mcp::status(State(config.clone())).await.0;
    let settings = crate::gateway::admin::status(State(config.clone())).await.0;
    let capabilities = crate::gateway::context::diagnostic_capabilities();
    let mut report = project(&mcp, &settings, &capabilities);
    let context = crate::gateway::context::integrations(State(config)).await.0;
    if let Some(checks) = report["checks"].as_array_mut() {
        let valid = context["services"].as_array().is_some_and(|services| {
            services.len() == 11
                && services.iter().all(|service| {
                    service["name"].is_string() && service["configured"].is_boolean()
                })
        });
        checks.push(item(
            "Vision Context integration inventory",
            if valid { "PASS" } else { "FAIL" },
            "Inventaire de configuration uniquement ; ne valide pas la fraicheur des donnees.",
        ));
        let decisions = crate::gateway::proposal::diagnostic_decisions();
        for (name, passed) in [
            "Approval sandbox approve",
            "Approval sandbox refuse",
            "Approval sandbox terminal decision",
            "Approval sandbox expiry",
        ]
        .into_iter()
        .zip(decisions)
        {
            checks.push(item(
                name,
                if passed { "PASS" } else { "FAIL" },
                "Logique de production sur une proposition jetable en memoire.",
            ));
        }
        checks.push(item(
            "Approval persistence",
            "SKIP",
            "Aucune ecriture dans le registre reel.",
        ));
    }
    Json(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_mcp_does_not_claim_a_successful_connection() {
        let result = project(
            &json!({"configured":true,"enabled":false,"tools":["search_titles"]}),
            &json!({"enabled":false,"mcpEnabled":false,"scopes":["status"]}),
            &json!({"actions":{"execute":false,"preview":true},"scopes":["status"]}),
        );
        assert_eq!(result["checks"][0]["status"], "WARN");
        assert_eq!(result["checks"][1]["status"], "SKIP");
        assert_eq!(result["checks"][2]["status"], "SKIP");
    }

    #[test]
    fn server_config_and_gateway_outputs_never_echo_secrets() {
        let result = project(
            &json!({"configured":true,"enabled":true,
                "tools":["search_titles","get_title","recently_watched","continue_watching","get_watchlist"],
                "api_key":"SECRET","url":"https://private.example/mcp"}),
            &json!({"enabled":true,"mcpEnabled":true,
                "scopes":["status"],"token":"SECRET"}),
            &json!({"actions":{"execute":false,"preview":true},"scopes":["status"]}),
        );
        assert_eq!(result["checks"][1]["status"], "PASS");
        assert_eq!(result["checks"][3]["status"], "PASS");
        assert_eq!(result["checks"][6]["status"], "SKIP");
        assert!(!result.to_string().contains("SECRET"));
        assert!(!result.to_string().contains("private.example"));
    }
}
