use super::*;

#[test]
fn catalog_has_no_notification_or_execution_tools() {
    assert!(!TOOLS.iter().any(|(name, _, _)| name.contains("execute")));
    assert!(!TOOLS
        .iter()
        .any(|(name, _, _)| name.starts_with("notifications/")));
}

#[test]
fn extended_read_tools_have_matching_scopes_and_bounded_schemas() {
    for scope in [
        "activity",
        "downloads",
        "trends",
        "playback",
        "storage",
        "tdarr",
        "requests",
        "objectives",
    ] {
        let name = format!("vision_{scope}");
        assert!(TOOLS
            .iter()
            .any(|(tool, required, _)| *tool == name.as_str() && *required == scope));
        assert_eq!(schema(&name)["additionalProperties"], false);
        let expected = if scope == "requests" {
            json!({"page":{"type":"integer","minimum":1,"maximum":crate::seerr::MAX_PAGE}})
        } else {
            json!({})
        };
        assert_eq!(schema(&name)["properties"], expected);
    }
}

#[test]
fn all_tools_have_unique_names_and_required_scopes() {
    let mut names = std::collections::HashSet::new();
    let mut required_scopes = std::collections::HashSet::new();
    for &(name, scope, description) in &TOOLS {
        assert!(names.insert(name), "duplicate MCP tool: {name}");
        assert!(!scope.is_empty(), "missing scope for {name}");
        assert!(
            !description.trim().is_empty(),
            "missing description for {name}"
        );
        assert_eq!(schema(name)["type"], "object", "invalid schema for {name}");
        required_scopes.insert(scope);
    }
    for scope in [
        "status",
        "libraries",
        "intelligence",
        "web",
        "playback",
        "propose",
        "portainer",
        "context",
    ] {
        assert!(required_scopes.contains(scope), "missing scope: {scope}");
    }
}

#[test]
fn proposal_catalog_never_advertises_execution() {
    let propose = TOOLS
        .iter()
        .find(|(name, _, _)| *name == "vision_propose")
        .expect("proposal tool");
    assert_eq!(propose.1, "propose");
    assert!(propose.2.contains("does not execute"));
    for (name, _, _) in TOOLS {
        assert!(!name.starts_with("vision_execute"));
        assert!(!name.contains("grab"));
    }
}

#[test]
fn web_and_action_contracts_never_advertise_write_execution() {
    let propose = schema("vision_propose");
    assert_eq!(
        propose["properties"]["target"]["additionalProperties"],
        false
    );
    assert_eq!(
        propose["properties"]["target"]["required"],
        json!(["mediaType", "externalId", "source"])
    );
    for name in [
        "vision_tmdb_search",
        "vision_tmdb_person_search",
        "vision_tvdb_search",
        "vision_wikipedia_search",
        "vision_wikidata_search",
    ] {
        let entry = TOOLS.iter().find(|(tool, _, _)| *tool == name).unwrap();
        assert_eq!(entry.1, "web");
        assert_eq!(schema(name)["additionalProperties"], false);
        assert!(schema(name)["properties"].get("url").is_none());
        assert!(schema(name)["properties"].get("token").is_none());
    }
}

#[test]
fn action_proposals_require_canonical_identity_in_mcp_schema() {
    let contract = schema("vision_propose");
    assert_eq!(
        contract["properties"]["target"]["required"],
        json!(["mediaType", "externalId", "source"])
    );
    assert!(contract["properties"]["kind"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .all(|kind| kind != "delete_media"));
}

#[test]
fn retired_portainer_proposals_are_historical_filters_not_new_actions() {
    let contract = schema("vision_propose");
    let target = &contract["properties"]["target"];
    assert_eq!(
        target["properties"]["mediaType"]["pattern"],
        "^(movie|series|artist)$"
    );
    assert_eq!(
        target["properties"]["source"]["enum"],
        json!(["tmdb", "tvdb", "lidarr"])
    );
    assert!(!contract["properties"]["kind"]["enum"]
        .as_array()
        .unwrap()
        .contains(&json!("portainer_restart")));
    let history = schema("vision_proposal_list");
    assert!(history["properties"]["kind"]["enum"]
        .as_array()
        .unwrap()
        .contains(&json!("portainer_restart")));
    assert!(TOOLS.iter().all(|(name, _, _)| *name != "vision_execute"));
}

#[test]
fn tdarr_remains_informational_and_never_advertises_action_tools() {
    assert!(TOOLS
        .iter()
        .any(|(name, scope, _)| { *name == "vision_tdarr" && *scope == "tdarr" }));
    assert!(!TOOLS
        .iter()
        .any(|(name, _, _)| { name.contains("tdarr") && *name != "vision_tdarr" }));
    let action_kinds = schema("vision_propose")["properties"]["kind"]["enum"]
        .as_array()
        .unwrap()
        .clone();
    assert!(action_kinds
        .iter()
        .all(|kind| { !kind.as_str().unwrap_or("").contains("tdarr") }));
}

#[test]
fn lidarr_artist_proposal_exposes_local_lidarr_identity_without_execution() {
    let target = &schema("vision_propose")["properties"]["target"];
    assert_eq!(
        target["properties"]["mediaType"]["pattern"],
        "^(movie|series|artist)$"
    );
    assert!(target["properties"]["source"]["enum"]
        .as_array()
        .unwrap()
        .contains(&json!("lidarr")));
    assert!(TOOLS.iter().all(|(name, _, _)| *name != "vision_execute"));
}

#[test]
fn proposal_status_is_scoped_read_only_and_typed() {
    let item = TOOLS
        .iter()
        .find(|(name, _, _)| *name == "vision_proposal_status")
        .expect("proposal status tool");
    assert_eq!(item.1, "propose");
    let args = schema("vision_proposal_status");
    assert_eq!(args["additionalProperties"], false);
    assert_eq!(args["required"], json!(["proposalId"]));
    assert_eq!(
        args["properties"]["proposalId"]["pattern"],
        "^[0-9a-f]{32}$"
    );
    assert!(TOOLS.iter().all(|(name, _, _)| !name.contains("execute")));
}

#[test]
fn proposal_list_is_read_only_scoped_and_bounded() {
    let item = TOOLS
        .iter()
        .find(|(name, _, _)| *name == "vision_proposal_list")
        .expect("proposal listing tool");
    assert_eq!(item.1, "propose");
    let args = schema("vision_proposal_list");
    assert_eq!(args["additionalProperties"], false);
    assert_eq!(args["properties"]["limit"]["maximum"], 20);
    assert_eq!(args["properties"]["offset"]["maximum"], 2000);
    assert!(args["properties"].get("origin").is_none());
    assert!(TOOLS.iter().all(|(name, _, _)| !name.contains("execute")));
}

#[test]
fn proposal_inbox_filters_are_server_bounded_and_do_not_accept_origin_override() {
    let props = schema("vision_proposal_list")["properties"].clone();
    assert_eq!(
        props["status"]["enum"],
        json!(["pending", "approved", "refused", "expired", "cancelled"])
    );
    assert_eq!(props["kind"]["enum"].as_array().unwrap().len(), 7);
    assert!(props.get("origin").is_none());
}

#[test]
fn arr_history_is_read_only_scoped_and_date_bounded() {
    let entry = TOOLS
        .iter()
        .find(|(name, _, _)| *name == "vision_arr_history")
        .unwrap();
    assert_eq!(entry.1, "libraries");
    let contract = schema("vision_arr_history");
    assert_eq!(contract["additionalProperties"], false);
    assert_eq!(contract["required"], json!(["source"]));
    assert_eq!(contract["properties"]["pages"]["maximum"], 4);
    assert_eq!(contract["properties"]["utcOffsetMinutes"]["maximum"], 840);
    assert!(contract["properties"].get("url").is_none());
    assert!(contract["properties"].get("execute").is_none());
}
