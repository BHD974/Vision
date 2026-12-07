use crate::Shared;
use axum::{extract::State, Json};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::Duration;

const DIAGNOSTIC_TIMEOUT: Duration = Duration::from_secs(25);
const REASONS: [&str; 6] = [
    "observed_media_similarity",
    "observed_genre_overlap",
    "observed_collection",
    "observed_people_overlap",
    "server_format_signal",
    "provider_trending",
];

fn status(check: &str, status: &str, explanation: &str) -> Value {
    json!({"check":check, "status":status, "explanation":explanation})
}

fn history_check(name: &str, profile: &Value) -> Value {
    match profile["coverage"].as_str() {
        Some("sample") if profile["sampleSize"].as_u64().unwrap_or(0) > 0 => status(
            name,
            "PASS",
            "Historique echantillonne ; les lectures sont propres a cette source.",
        ),
        Some("sample") => status(
            name,
            "WARN",
            "Historique accessible, sans lecture exploitable.",
        ),
        _ => status(name, "SKIP", "Source absente ou historique indisponible."),
    }
}

/// Projects a provider response into bounded aggregates without media or viewer identities.
pub(super) fn project(source: &Value) -> Value {
    let rows = source["results"].as_array();
    let mut reasons = BTreeMap::new();
    for reason in REASONS {
        reasons.insert(reason, 0_usize);
    }
    let mut unrecognized = 0_usize;
    let mut movies = 0_usize;
    let mut series = 0_usize;
    let mut anime = 0_usize;
    for item in rows.into_iter().flatten().take(40) {
        match item["discoveryCategory"].as_str() {
            Some("anime") => anime += 1,
            Some("tv") => series += 1,
            _ if item["mediaType"] == "movie" => movies += 1,
            _ => {}
        }
        let reason = item["reason"].as_str().unwrap_or_default();
        if let Some(count) = reasons.get_mut(reason) {
            *count += 1;
        } else {
            unrecognized += 1;
        }
    }
    let observed = [
        "observed_media_similarity",
        "observed_genre_overlap",
        "observed_collection",
        "observed_people_overlap",
    ]
    .iter()
    .map(|name| reasons.get(name).copied().unwrap_or_default())
    .sum::<usize>();
    let plex = &source["historyProfile"]["plex"];
    let quven = &source["historyProfile"]["quven"];
    let has_history = [plex, quven]
        .iter()
        .any(|profile| profile["sampleSize"].as_u64().unwrap_or(0) > 0);
    let requests_complete = source["catalogCoverage"]["requests"] == true;
    let observed_status = if !has_history {
        "SKIP"
    } else if observed == 0 {
        "WARN"
    } else {
        "PASS"
    };
    let mut identities = std::collections::HashSet::new();
    let mut invalid = 0;
    let mut duplicates = 0;
    for item in rows.into_iter().flatten().take(40) {
        match (item["mediaType"].as_str(), item["id"].as_u64()) {
            (Some(kind @ ("movie" | "tv")), Some(id)) if id > 0 => {
                if !identities.insert((kind, id)) {
                    duplicates += 1;
                }
            }
            _ => invalid += 1,
        }
    }
    let checks = [
        history_check("Historique Plex", plex),
        history_check("Historique Quven", quven),
        status(
            "Recommandations liees aux lectures",
            observed_status,
            "PASS confirme des suggestions avec une preuve observee ; WARN indique uniquement des tendances.",
        ),
        status(
            "Registre demandes Seerr",
            if requests_complete { "PASS" } else { "WARN" },
            "Une couverture partielle ne permet pas de confirmer l'absence de demandes.",
        ),
        status(
            "Catalogue Radarr",
            if source["catalogCoverage"]["radarr"] == true { "PASS" } else { "WARN" },
            "Les exclusions ne sont completes que si le catalogue est accessible.",
        ),
        status(
            "Catalogue Sonarr",
            if source["catalogCoverage"]["sonarr"] == true { "PASS" } else { "WARN" },
            "Les exclusions ne sont completes que si le catalogue est accessible.",
        ),
        status(
            "Recherche animes",
            if source["animeDiscovery"]["completedWithinDeadline"] == true
                && source["animeDiscovery"]["pagesRead"].as_u64().unwrap_or(0) > 0
            {
                "PASS"
            } else {
                "WARN"
            },
            "L'absence de candidats ne prouve pas l'absence d'animes dans le catalogue.",
        ),
        status(
            "Identites canoniques et doublons",
            if rows.is_none_or(Vec::is_empty) {
                "SKIP"
            } else if invalid > 0 || duplicates > 0 {
                "FAIL"
            } else {
                "PASS"
            },
            "Controle des identifiants TMDb positifs et uniques par type, sans exposer les titres.",
        ),
        status(
            "Couverture des echantillons",
            if rows.is_none_or(Vec::is_empty) {
                "SKIP"
            } else if source["seedCoverage"]["selected"].as_u64().unwrap_or(0) == 0
                || source["seedCoverage"]["canonical"].as_u64().unwrap_or(0) == 0
            {
                "WARN"
            } else {
                "PASS"
            },
            "Les suggestions observees proviennent de graines canoniques ; cela ne prouve pas leur pertinence.",
        ),
        status(
            "Raisons de recommandation",
            if rows.is_none_or(Vec::is_empty) {
                "SKIP"
            } else if unrecognized > 0 {
                "WARN"
            } else {
                "PASS"
            },
            "Chaque suggestion doit avoir une raison reconnue ; cela ne mesure pas sa pertinence.",
        ),
    ];
    json!({
        "schemaVersion": 1,
        "mode": "read-only",
        "component": "Discovery Intelligence",
        "checks": checks,
        "candidates": {
            "total": rows.map_or(0, |items| items.len().min(40)),
            "films": movies,
            "series": series,
            "animes": anime,
            "linkedToObservedHistory": observed,
            "reasons": reasons,
            "otherReasons": unrecognized,
            "invalidIdentities": invalid,
            "duplicateIdentities": duplicates
        },
        "coverage": {
            "canonicalSeeds": source["seedCoverage"]["canonical"].as_u64(),
            "plexCanonicalSeeds": source["seedCoverage"]["plexCanonical"].as_u64(),
            "quvenCanonicalSeeds": source["seedCoverage"]["quvenCanonical"].as_u64(),
            "selectedSeeds": source["seedCoverage"]["selected"].as_u64(),
            "relatedCandidates": source["seedCoverage"]["relatedCandidates"].as_u64(),
            "collectionCandidates": source["seedCoverage"]["collectionCandidates"].as_u64(),
            "plexSampleSize": plex["sampleSize"].as_u64(),
            "quvenSampleSize": quven["sampleSize"].as_u64(),
            "observedDetails": source["peopleDiscovery"]["observedDetails"].as_u64(),
            "candidateDetailsRead": source["peopleDiscovery"]["candidateDetailsRead"].as_u64(),
            "animePagesRead": source["animeDiscovery"]["pagesRead"].as_u64()
        },
        "notes": "Compteurs d'echantillons et preuves par serveur, jamais un profil personnel."
    })
}

/// Executes a bounded read-only Discovery probe and returns aggregate evidence only.
pub(crate) async fn run(State(config): State<Shared>) -> Json<Value> {
    if config.seerr.read().await.is_none() {
        return Json(json!({
            "schemaVersion":1,
            "mode":"read-only",
            "component":"Discovery Intelligence",
            "checks":[status("Discovery Seerr","SKIP","Seerr n'est pas configure.")],
        }));
    }
    match tokio::time::timeout(
        DIAGNOSTIC_TIMEOUT,
        crate::seerr::discovery_trending(State(config)),
    )
    .await
    {
        Ok(Ok(Json(value))) => Json(project(&value)),
        Ok(Err(_)) => Json(json!({
            "schemaVersion":1,
            "mode":"read-only",
            "component":"Discovery Intelligence",
            "checks":[status("Discovery Seerr","FAIL","Le moteur de suggestions n'a pas repondu correctement.")],
        })),
        Err(_) => Json(json!({
            "schemaVersion":1,
            "mode":"read-only",
            "component":"Discovery Intelligence",
            "checks":[status("Discovery Seerr","FAIL","Le delai maximal du diagnostic est depasse.")],
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_evidence_without_leaking_media_or_account_fields() {
        let source = json!({
            "results":[
                {"mediaType":"movie","title":"PERSONAL MEDIA","reason":"observed_collection"},
                {"mediaType":"tv","discoveryCategory":"anime","reason":"provider_trending"}
            ],
            "historyProfile":{
                "plex":{"coverage":"sample","sampleSize":2,"accountId":"SECRET"},
                "quven":{"coverage":"unavailable"}
            },
            "catalogCoverage":{"radarr":true,"sonarr":true,"requests":false},
            "peopleDiscovery":{"observedDetails":1,"candidateDetailsRead":0},
            "animeDiscovery":{"completedWithinDeadline":true,"pagesRead":1},
            "seedCoverage":{"canonical":3,"plexCanonical":2,"quvenCanonical":2},
            "api_key":"SECRET"
        });
        let result = project(&source);
        assert_eq!(result["candidates"]["linkedToObservedHistory"], 1);
        assert_eq!(result["candidates"]["animes"], 1);
        assert_eq!(result["coverage"]["plexCanonicalSeeds"], 2);
        assert_eq!(result["coverage"]["quvenCanonicalSeeds"], 2);
        assert_eq!(result["checks"][3]["status"], "WARN");
        let serialized = result.to_string();
        assert!(!serialized.contains("PERSONAL MEDIA"));
        assert!(!serialized.contains("SECRET"));
    }

    #[test]
    fn canonical_checks_detect_duplicates_without_confusing_media_types() {
        let source = json!({"results":[
            {"mediaType":"movie","id":42,"reason":"provider_trending"},
            {"mediaType":"tv","id":42,"reason":"provider_trending"},
            {"mediaType":"movie","id":42,"reason":"provider_trending"},
            {"mediaType":"tv","id":0,"reason":"unknown"}
        ]});
        let result = project(&source);
        assert_eq!(result["candidates"]["duplicateIdentities"], 1);
        assert_eq!(result["candidates"]["invalidIdentities"], 1);
        assert_eq!(result["checks"][7]["status"], "FAIL");
        assert_eq!(result["checks"][8]["status"], "WARN");
        assert_eq!(project(&json!({}))["checks"][7]["status"], "SKIP");
    }

    #[test]
    fn sample_coverage_is_distinct_from_recommendation_quality() {
        let input = json!({
            "results":[{"mediaType":"movie","id":9,"reason":"observed_media_similarity"}],
            "historyProfile":{"plex":{"coverage":"sample","sampleSize":1}},
            "seedCoverage":{"canonical":1,"selected":1},
            "catalogCoverage":{"requests":true,"radarr":true,"sonarr":true},
            "animeDiscovery":{"completedWithinDeadline":true,"pagesRead":1}
        });
        let result = project(&input);
        let checks = result["checks"].as_array().unwrap();
        assert_eq!(checks[8]["status"], "PASS");
        assert_eq!(result["candidates"]["linkedToObservedHistory"], 1);

        let without_seeds = project(&json!({
            "results":[{"mediaType":"movie","id":9,"reason":"provider_trending"}]
        }));
        assert_eq!(without_seeds["checks"][8]["status"], "WARN");
        assert_eq!(project(&json!({}))["checks"][8]["status"], "SKIP");
    }

    #[test]
    fn reported_trends_are_not_mistaken_for_personalized_recommendations() {
        let source = json!({
            "results":[{"mediaType":"movie","reason":"provider_trending"}],
            "historyProfile":{
                "plex":{"coverage":"sample","sampleSize":5},
                "quven":{"coverage":"sample","sampleSize":0}
            },
            "catalogCoverage":{"requests":true,"radarr":true,"sonarr":true},
            "animeDiscovery":{"completedWithinDeadline":true,"pagesRead":2}
        });
        let result = project(&source);
        assert_eq!(result["checks"][2]["status"], "WARN");
        assert_eq!(result["candidates"]["linkedToObservedHistory"], 0);
    }
}
