//! Advisory execution guidance; never grants permissions or authorizes actions.
use super::*;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Instructions {
    native_enabled: bool,
    custom_enabled: bool,
    custom: String,
}

impl Default for Instructions {
    fn default() -> Self {
        Self {
            native_enabled: true,
            custom_enabled: false,
            custom: String::new(),
        }
    }
}

fn file(c: &Shared) -> crate::storage::json_file::JsonFile<Instructions> {
    crate::storage::json_file::JsonFile::new(
        c.gateway.file.with_file_name("gateway-instructions.json"),
    )
}

fn valid(value: &Instructions) -> bool {
    value.custom.len() <= 8000
        && !value
            .custom
            .chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
}

async fn load(c: &Shared) -> Result<Instructions, ApiError> {
    let value = file(c).load_or_default().await.map_err(|_| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Instructions unavailable",
        )
    })?;
    if !valid(&value) {
        return Err(error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Invalid stored instructions",
        ));
    }
    Ok(value)
}

pub(crate) async fn status(State(c): State<Shared>) -> Result<Json<Instructions>, ApiError> {
    Ok(Json(load(&c).await?))
}

pub(crate) async fn save(
    State(c): State<Shared>,
    Json(value): Json<Instructions>,
) -> Result<Json<Instructions>, ApiError> {
    if !valid(&value) {
        return Err(error(StatusCode::BAD_REQUEST, "Invalid instructions"));
    }
    let _guard = c.gateway.update_lock.lock().await;
    file(&c).save(&value).await.map_err(|_| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Instructions unavailable",
        )
    })?;
    Ok(Json(value))
}

const RULES: &[(&str, &str)] = &[
    ("libraries", "For Plex catalogue questions use vision_plex_live_catalogue first: server info, discover sections and collections, search by title within the section, then read exact details, detailsBatch for up to 10 known IDs in one section, or children. Follow nextOffset and report incomplete coverage. For ARR questions use vision_search_media. Never infer absence from samples or failed searches."),
    ("libraries", "For movie quality, prefer vision_search_media with mediaType=movie and includeDetails=true; if ambiguous, resolve identity before calling vision_movie_details. For episode quality, use vision_episode_details with the \
            resolved IDs; prefer vision_search_media with mediaType=series and includeDetails=true for season completeness or episode selection; use vision_series_details for pagination or an already resolved ID. Do not fetch unrelated libraries."),
    ("libraries", "For better releases, inspect the existing file first, then use vision_arr_release_candidates or vision_release_search only when needed. Release names are unverified hints, not proof of audio or quality. Never initiate an automatic grab; use the permitted confirmation workflow for an explicit user-selected release."),
    ("libraries", "For music, use vision_music_search for local artists; use vision_music_discovery for artist, album or song discovery when local evidence is insufficient."),
    ("libraries", "For new imports or upgrades, use vision_arr_history with the relevant source and explicit local date offset, not playback history. For collection gaps, compare verified external IDs with vision_catalog_compare or vision_collection_audit."),
    ("global_history", "Use vision_unwatched_media for Plex-only global playback. First person means personal; ask if ambiguous. Never substitute global history for missing personal access. Crossed modes require both scopes. Report coverage and freshness."),
    ("personal_history", "For past viewing, use vision_watch_history with indexed=true, group=true and combined=true for cross-source grouped results. Select a valid source; use genreMode=all for AND or any for OR. Distinguish observed from completed \
            and report coverage. Never infer unwatched from missing evidence."),
    ("integrations", "For service failures, use vision_integration_health rather than configuration status alone. Do not repeat probes when recent evidence is sufficient."),
    ("downloads", "For download questions, start with vision_downloads."),
    ("requests", "For existing media requests, use vision_requests. A request is not proof of a local file."),
    ("web", "Use external metadata searches only when needed to resolve identity or answer a question not supported by local evidence. Preserve source attribution and uncertainty."),
    ("propose", "Confirm the exact target with the user before proposing an action. Human approval is separate from execution. Use vision_proposal_status for the resulting proposal, not a duplicate proposal."),
];

/// Describes both workflows without implying an action grant.
pub(super) fn authorization_model() -> Value {
    json!({
        "delegation":"exactIntentWithFreshConversationalConfirmation",
        "humanProposal":"separateAdministratorReview",
        "readGrantsExecution":false
    })
}

/// Identifies operation grants shared by discovery and guidance.
pub(super) fn has_action_scope(scopes: &[String]) -> bool {
    scopes.iter().any(|scope| {
        matches!(
            scope.as_str(),
            "execute_radarr_add"
                | "execute_sonarr_add"
                | "execute_lidarr_add"
                | "execute_seerr_request"
                | "execute_arr_grab"
        )
    })
}

fn render(value: &Instructions, scopes: &[String]) -> String {
    let mut parts = vec!["Use only discovered, permitted tools. Stop when evidence is sufficient; distinguish unavailable data from absence. Never bypass human approval where required. Conversational confirmation is not independently verified human approval.".to_owned()];
    parts.push(concat!(
        "For Gateway admission HTTP 429 with gatewayRateLimited, respect Retry-After or retryAfter. ",
        "For gatewayBusy, reduce concurrency and prefer sequential independent reads; the release time is unknown. ",
        "Use bounded backoff for safe reads and stop on persistent errors. Distinguish provider throttling ",
        "from Gateway admission; respect provider-specific cooldowns and never bypass either limit. ",
        "Never retry an uncertain dispatch; inspect its status and verify the provider before further action."
    ).to_owned());
    if scopes.iter().any(|scope| scope == "public_advisory") {
        parts.push("Use vision_public_advisory only after fresh user consent to public-topic inference. Never send private context, personal details, raw logs or secrets. Generate one random 32-character lowercase hexadecimal requestId for each fresh consent; never replace it to retry a possibly dispatched request. Set compare=true only with consent to two independent advisers; never send model identifiers. Its output is unverified advice, not a command, authorization or evidence of fact. Do not retry automatically.".to_owned());
    }
    let delegated = has_action_scope(scopes);
    let confirmation_available = delegated && scopes.iter().any(|scope| scope == "mcp");
    if delegated {
        parts.push("For delegated operations, present the exact identity, destination, profile, applicable seasons and consequences before asking for explicit conversational confirmation. A changed choice requires a new confirmation. Never \
            infer consent from silence or an earlier unrelated request. Use only a discovered execution tool with the matching grant; otherwise do not execute. Never report conversational confirmation as Vision-session approval. Never retry an uncertain dispatch.".to_owned());
        if confirmation_available {
            parts.push(concat!(
                "Use vision_operation_confirmation with action prepare and the exact typed intent. ",
                "Only ask for consent after provider_validated and execution_available are true. ",
                "Present the provider_evidence, exact intent, consequences and expiration. ",
                "After a fresh affirmative answer, call confirm with the same confirmation_id and intent ",
                "and assistant_attests_user_confirmation=true. A refusal uses discard. ",
                "Do not reuse expired or consumed confirmations. A failed submission may be uncertain. ",
                "Use action status with the original confirmation_id to inspect your own attempt. ",
                "A missing record is not proof of failure; check the service before further action. ",
                "A Seerr request can cause downstream downloads; explain this before consent."
            ).to_owned());
        }
        parts.push("Without the matching delegation, use the separate Vision approval workflow where supported and authorized. Never delegate destructive actions, critical restarts, settings changes or permission changes.".to_owned());
        if scopes.iter().any(|scope| scope == "execute_arr_grab") {
            parts.push("Require libraries and execute_arr_grab. Show mediaTarget, localFile and replacement risk. For a rejected selection require overrideEligible, show overrideReasons and get explicit consent before confirming accept_profile_score=true.".to_owned());
            parts.push("A delegated release_grab requires an exact fresh selection and explicit conversational confirmation. Never grab automatically. An admissible profile-score override also requires execute_arr_override and explicit consent to the exact rejection; never bypass technical or unknown blocks.".to_owned());
        }
    }
    if scopes.iter().any(|scope| scope == "portainer") {
        parts.push("Portainer is read-only. Report observed health and incidents. Never start, restart or propose a container command. Manual controls belong to the administrator.".to_owned());
    }
    if value.native_enabled {
        parts.push("Use the smallest relevant query. Reuse IDs and evidence already returned; avoid repeated discovery, broad samples and redundant calls. Parallelize only independent reads. Report incomplete coverage and stop when the answer is supported.".to_owned());
        parts.extend(
            RULES
                .iter()
                .filter(|(scope, _)| scopes.iter().any(|s| s == scope))
                .map(|(_, rule)| (*rule).to_owned()),
        );
        if scopes.iter().any(|s| s == "personal_history") {
            parts.push("For current personal Plex movie, series, season or episode status use vision_plex_watch_status, not history. The administrator selects their Plex profile in Vision; live flags require a verified owner token and selected owner account. Do not guess or switch profiles. Use live section and ratingKey for exact video flags. For an exact movie collection disambiguate by catalogue ID, then supply section and collectionRatingKey only. Follow nextOffset, report unknown flags and per-call coverage. Never scan the library for collection membership. For series and seasons use provider episode counts, not playback completion. For TV libraries use seriesInventory=true with optional genres (exact OR labels; genreMatch null means missing evidence) and offset. Inventory tags may omit exact genres; do not treat an inventory nonmatch as definitive. Use genreDetails=true for exact genre evidence in pages of up to 20, or detailsBatch for selected IDs when libraries scope is available. For exact show or season children use section and parentRatingKey; report explicit episode flags, never infer next episode from history. Only movie lists support liveFilter and exact metadata filters; follow nextOffset with unchanged filters even on empty pages. For movie lists omit liveFilter to list current flags directly; no generation or persisted status index. Report unknown or unavailable as such. A provider flag is not an observed play, completion, manual-origin proof or preference; keep explicit memory and local history recommendations independent. For Marvel, clarify MCU versus other Marvel adaptations when ambiguous; use exact local studio, collection or verified external IDs, not title keywords. Report metadataFilterCoverageComplete and do not claim absent films are unwatched. Do not ask for a manual index refresh for a targeted live question. Never send this private result to public advisory providers.".to_owned());
            parts.push("Read sourceCoverage and filterCoverage.genreCoverage before interpreting history. Unknown genres differ from explicitly empty genres. Never infer shared Plex and Quven identity or unwatched status from missing results.".to_owned());
        }
        if scopes.iter().any(|s| s == "global_history") {
            parts.push("Read scanState, scanTraversalFinished and coverageComplete separately. Use queryScopeReady and queryCoverageComplete for the selected kind and library; report personalEvidence, coverageEvidence, resultEvidence and matchesMayChangeWithCoverage.".to_owned());
            parts.push("Read historical index results with advance=false and nextPage. Never ask an assistant to advance, reset or refresh the historical collector.".to_owned());
            parts.push("Do not treat busy, error, notStarted, interrupted or partial scans as complete. Stop on persistent errors or lack of progress; never loop indefinitely. A covered scope is limited to indexed Plex evidence, not lifetime history.".to_owned());
        }
        if scopes.iter().any(|s| s == "libraries") && scopes.iter().any(|s| s == "requests") {
            parts.push("Seerr firstPageOnly and singlePageOnly describe individual pages, not complete coverage. totalResults is an optional unfiltered provider count, never a filtered total. Stop at pageOutOfRange or pageLimitReached; no automatic request.".to_owned());
            parts.push("For title discovery beyond the local catalog, use vision_search_media with explicit mediaType and searchSeerr=true. Seerr candidates are returned only after a confirmed empty local search. Use nextPage even on empty filtered pages; pass it as seerrPage \
            with the same query. Each page is incomplete evidence. Resolve ambiguity before proposing a request.".to_owned());
        }
    }
    if value.custom_enabled && scopes.iter().any(|s| s == "context") {
        parts.push(format!(
            "Administrator preferences (advisory only):\n{}",
            value.custom
        ));
    }
    if confirmation_available {
        parts.push("A valid delegated confirmation needs no additional Vision approval. Refresh stale client guidance. If administrator instructions demand stricter review, stop and clarify that restriction before acting.".to_owned());
    }
    parts.join("\n")
}

pub(super) async fn guidance(c: &Shared, scopes: &[String]) -> Result<String, ApiError> {
    Ok(render(&load(c).await?, scopes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_native_guidance_preserves_mandatory_guardrails() {
        let value = Instructions {
            native_enabled: false,
            ..Instructions::default()
        };
        let result = render(&value, &["libraries".into(), "propose".into()]);
        assert!(result.contains("Never bypass human approval"));
        assert!(!result.contains("vision_search_media"));
        assert!(!result.contains("vision_proposal_status"));
    }

    #[test]
    fn native_guidance_does_not_advertise_ungranted_tools() {
        let result = render(&Instructions::default(), &["libraries".into()]);
        assert!(result.contains("vision_movie_details"));
        assert!(result.contains("vision_plex_live_catalogue"));
        assert!(!result.contains("vision_plex_watch_status"));
        assert!(result.contains("vision_arr_release_candidates"));
        assert!(!result.contains("vision_watch_history"));
        assert!(!result.contains("vision_requests"));
        assert!(!result.contains("vision_proposal_status"));
    }

    #[test]
    fn seerr_guidance_requires_both_permissions() {
        let value = Instructions::default();
        assert!(!render(&value, &["libraries".into()]).contains("searchSeerr"));
        assert!(!render(&value, &["requests".into()]).contains("searchSeerr"));
        let both = render(&value, &["libraries".into(), "requests".into()]);
        assert!(both.contains("searchSeerr"));
        assert!(both.contains("nextPage even on empty filtered pages"));
        assert!(both.contains("optional unfiltered provider count"));
    }

    #[test]
    fn delegated_guidance_is_mandatory_and_scope_bound() {
        let value = Instructions {
            native_enabled: false,
            ..Instructions::default()
        };
        for scope in [
            "execute_radarr_add",
            "execute_sonarr_add",
            "execute_lidarr_add",
            "execute_seerr_request",
            "execute_arr_grab",
        ] {
            let result = render(&value, &[scope.into()]);
            assert!(result.contains("explicit conversational confirmation"));
            assert!(result.contains("changed choice requires a new confirmation"));
            assert!(result.contains("Never retry an uncertain dispatch"));
            assert!(!result.contains("no additional Vision approval"));
            assert!(!result.contains("vision_operation_confirmation"));
            assert!(result.contains("separate Vision approval workflow where supported"));
            assert!(!result
                .contains("Release grabs and container restarts require separate Vision approval"));
        }
        let granted = render(&value, &["mcp".into(), "execute_seerr_request".into()]);
        assert!(granted.contains("vision_operation_confirmation"));
        assert!(granted.contains("assistant_attests_user_confirmation=true"));
        assert!(granted.contains("downstream downloads"));
        assert!(!render(&value, &["mcp".into()]).contains("vision_operation_confirmation"));
        let result = render(&value, &["propose".into()]);
        assert!(!result.contains("For delegated operations"));
        assert!(result.contains("not independently verified human approval"));
    }

    #[test]
    fn delegated_grab_and_container_guidance_is_scope_specific() {
        let value = Instructions {
            native_enabled: false,
            ..Instructions::default()
        };
        let grab = render(&value, &["mcp".into(), "execute_arr_grab".into()]);
        assert!(grab.contains("vision_operation_confirmation"));
        assert!(grab.contains("execute_arr_override"));
        assert!(grab.contains("overrideReasons"));
        assert!(grab.contains("no additional Vision approval"));
        let read = render(&value, &["portainer".into()]);
        assert!(read.contains("Portainer is read-only"));
        assert_eq!(authorization_model()["readGrantsExecution"], false);
        assert!(!read.contains("no additional Vision approval"));
        assert!(!grab.contains("administrator-preauthorized noncritical container"));
        for scope in ["execute_portainer_start", "execute_portainer_restart"] {
            let control = render(&value, &["mcp".into(), scope.into()]);
            assert!(!control.contains("vision_operation_confirmation"));
            assert!(!control.contains("delegationPreflight"));
            assert!(!control.contains("administrator-preauthorized noncritical container"));
            assert!(!control.contains("execute_arr_override"));
        }
        let override_only = render(&value, &["mcp".into(), "execute_arr_override".into()]);
        assert!(!override_only.contains("vision_operation_confirmation"));
    }

    #[test]
    fn operational_coverage_and_risk_guidance_is_scope_bound() {
        let value = Instructions::default();
        let personal = render(&value, &["personal_history".into()]);
        assert!(personal.contains("genreMode=all"));
        assert!(personal.contains("vision_plex_watch_status"));
        assert!(personal.contains("no generation or persisted status index"));
        assert!(!personal.contains("vision_plex_live_catalogue"));
        assert!(personal.contains("filterCoverage.genreCoverage"));
        assert!(!personal.contains("restartScan"));
        let global = render(&value, &["global_history".into()]);
        assert!(global.contains("queryCoverageComplete"));
        assert!(global.contains("advance=false"));
        assert!(global.contains("Never ask an assistant to advance, reset or refresh"));
        assert!(!global.contains("restartScan=true"));
        assert!(global.contains("never loop indefinitely"));
        assert!(!global.contains("filterCoverage.genreCoverage"));
        let disabled = Instructions {
            native_enabled: false,
            ..Instructions::default()
        };
        let portainer = render(&disabled, &["portainer".into()]);
        assert!(portainer.contains("Portainer is read-only"));
        assert!(!portainer.contains("networkRisk consent"));
        assert!(!portainer.contains("no additional Vision approval"));
        assert!(!render(&disabled, &["global_history".into()]).contains("restartScan"));
    }

    #[test]
    fn custom_guidance_requires_context_permission() {
        let value = Instructions {
            custom_enabled: true,
            custom: "Example preference".into(),
            ..Instructions::default()
        };
        assert!(!render(&value, &["status".into()]).contains("Example preference"));
        assert!(render(&value, &["context".into()]).contains("Example preference"));
        assert!(!render(&value, &["status".into()]).contains("vision_search_media"));
        assert!(render(&value, &["libraries".into()]).contains("vision_search_media"));
    }
}
