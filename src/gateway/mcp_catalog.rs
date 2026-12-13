//! Explicit MCP tool catalog, scopes and argument schemas.
use super::*;

pub(super) const TOOLS: [(&str, &str, &str); 42] = [
    (
        "vision_search_media",
        "libraries",
        "Search the full local Radarr/Sonarr catalog by title or alias, including items outside library samples. Use this first for specific movie or series questions, then call details with the returned ID.",
    ),
    (
        "vision_movie_details",
        "libraries",
        "Read technical details of a local Radarr movie by ID",
    ),
    (
        "vision_episode_details",
        "libraries",
        "Read a Sonarr episode and its technical file details by series and episode ID",
    ),
    (
        "vision_series_details",
        "libraries",
        "List episodes of a Sonarr series, optionally filtered by season",
    ),
    (
        "vision_music_search",
        "libraries",
        "Search artists in the local Lidarr library",
    ),
    (
        "vision_music_discovery",
        "libraries",
        "Discover artists by artist, album or song search using configured music providers",
    ),
    (
        "vision_media_doctor",
        "intelligence",
        "Inspect Radarr metadata for missing files and quality anomalies",
    ),
    (
        "vision_discovery",
        "intelligence",
        "Read movie and series recommendations with catalog coverage",
    ),
    (
        "vision_wikipedia_search",
        "web",
        "Search Wikipedia article titles and summaries without credentials",
    ),
    (
        "vision_wikipedia_read",
        "web",
        "Read bounded Wikipedia article source and cite the page",
    ),
    (
        "vision_wikidata_search",
        "web",
        "Find Wikidata entities and stable Q identifiers",
    ),
    (
        "vision_tmdb_search",
        "web",
        "Search TMDb movies and television with configured personal access token",
    ),
    (
        "vision_tmdb_person_search",
        "web",
        "Search TMDb for people and return bounded IDs, names and departments; caller must resolve exact person identity before director filmography audit.",
    ),
    (
        "vision_tvdb_search",
        "web",
        "Search TheTVDB movies or series with configured project API credentials",
    ),
    (
        "vision_tmdb_collection",
        "libraries",
        "Fetch exact TMDb collection membership by verified numeric collection ID, then audit returned movie IDs in Radarr; results describe TMDb membership at request time, not universal media absence.",
    ),
    (
        "vision_tmdb_director",
        "libraries",
        "Read exact TMDb director movie credits by person ID and audit those IDs against Radarr. Credits represent TMDb at request time, not an exhaustive lifetime filmography or proof of global media absence.",
    ),
    (
        "vision_collection_audit",
        "libraries",
        "Audit up to 100 caller-supplied TMDb movie IDs against the complete Radarr catalogue; does not establish a canonical or exhaustive franchise list or global media absence.",
    ),
    (
        "vision_catalog_compare",
        "libraries",
        "Compare canonical TMDb movie and TVDB series IDs against local Radarr/Sonarr catalogues",
    ),
    ("vision_activity", "activity", "Recent activity"),
    ("vision_downloads", "downloads", "Download queue summary"),
    ("vision_trends", "trends", "Predictive trends"),
    (
        "vision_release_search",
        "libraries",
        "Search Prowlarr release titles without grabbing; language and identity are unverified",
    ),
    (
        "vision_arr_profiles",
        "libraries",
        "Read installed Sonarr or Radarr custom formats and quality profiles without modifying them",
    ),
    (
        "vision_release_policy",
        "libraries",
        "Compare a candidate release title with user-configured ARR format names and quality policy, without verifying audio or initiating a grab",
    ),
    (
        "vision_arr_release_candidates",
        "libraries",
        "Read ARR-classified candidates: Sonarr requires seriesId and episodeId; Radarr requires movieId. No verified audio or grabs",
    ),
    (
        "vision_arr_history",
        "libraries",
        "Read bounded Radarr, Sonarr or Lidarr import history, distinguishing new media imports, file upgrades and uncertain classifications. Supports source-local dates with explicit UTC offset and pagination; never use playback history for this task.",
    ),
    ("vision_playback", "playback", "Currently active playback only; use vision_watch_history for past viewing."),
    (
        "vision_watch_history",
        "playback",
        "Read actual past Plex or Quven playback events, including titles, without viewer identities. Scan up to four source pages per call with optional title and kind filters; continue pagination even when no matches are returned. Use for watched media, not vision_activity or active playback.",
    ),
    ("vision_storage", "storage", "Storage summary"),
    ("vision_tdarr", "tdarr", "Transcoding resources"),
    ("vision_requests", "requests", "Seerr requests"),
    ("vision_objectives", "objectives", "Quality objectives"),
    ("vision_status", "status", "Version et état de Vision"),
    (
        "vision_integrations",
        "integrations",
        "Configuration status only; not a live health check",
    ),
    (
        "vision_integration_health",
        "integrations",
        "Run bounded read-only live probes for 11 configured integrations, distinguishing configuration, reachability and timeout; no sensitive upstream payload is returned.",
    ),
    ("vision_libraries", "libraries", "Library counts and first 50 sample items only; never use samples to establish absence. Use vision_search_media for specific titles."),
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
        "Submit a proposal for human review only; approval records a decision and does not execute an action",
    ),
    (
        "vision_proposal_status",
        "propose",
        "Read the decision and execution state of one proposal created by this Gateway key; cannot approve or execute",
    ),
    (
        "vision_proposal_list",
        "propose",
        "List up to 20 recent proposals from this Gateway key only, with bounded pagination and read-only human decision/dispatch state",
    ),
];

pub(super) fn rpc_error(id: Value, code: i32, message: &str) -> Json<Value> {
    Json(json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}}))
}

pub(super) fn schema(name: &str) -> Value {
    if name == "vision_arr_release_candidates" {
        json!({"type":"object","additionalProperties":false,"required":["source"],
        "properties":{"source":{"type":"string","enum":["sonarr","radarr"]},
            "movieId":{"type":"integer","minimum":1},
            "seriesId":{"type":"integer","minimum":1},
            "episodeId":{"type":"integer","minimum":1}},
        "oneOf":[
            {"properties":{"source":{"const":"radarr"}},"required":["movieId"],
                "not":{"anyOf":[{"required":["seriesId"]},{"required":["episodeId"]}]}},
            {"properties":{"source":{"const":"sonarr"}},"required":["seriesId","episodeId"],
                "not":{"required":["movieId"]}}
        ]})
    } else if name == "vision_release_policy" {
        json!({"type":"object","additionalProperties":false,"required":["source","title"],
            "properties":{"source":{"type":"string","enum":["sonarr","radarr"]},
                "title":{"type":"string","minLength":1,"maxLength":500},
                "qualityProfileId":{"type":"integer","minimum":1}}})
    } else if name == "vision_arr_profiles" {
        json!({"type":"object","additionalProperties":false,"required":["source"],
            "properties":{"source":{"type":"string","enum":["sonarr","radarr"]},
                "kind":{"type":"string","enum":["both","customFormats","qualityProfiles"]},
                "offset":{"type":"integer","minimum":0,"maximum":10000}}})
    } else if name == "vision_release_search" {
        json!({"type":"object","additionalProperties":false,"required":["query"],
            "properties":{"query":{"type":"string","minLength":1,"maxLength":180}}})
    } else if name == "vision_arr_history" {
        json!({"type":"object","additionalProperties":false,"required":["source"],
            "properties":{"source":{"type":"string","enum":["radarr","sonarr","lidarr"]},
                "page":{"type":"integer","minimum":1,"maximum":200000},
                "pages":{"type":"integer","minimum":1,"maximum":4},
                "kind":{"type":"string","enum":["new","upgrade","unknown"]},
                "after":{"type":"string","description":"Inclusive local YYYY-MM-DD"},
                "before":{"type":"string","description":"Inclusive local YYYY-MM-DD"},
                "utcOffsetMinutes":{"type":"integer","minimum":-720,"maximum":840,
                    "description":"Offset of requested local date, e.g. 240 for UTC+04:00"}}})
    } else if name == "vision_watch_history" {
        json!({"type":"object","additionalProperties":false,"required":["source"],
            "properties":{"source":{"type":"string","enum":["plex","quven"]},
                "page":{"type":"integer","minimum":0,"maximum":200000},
                "pages":{"type":"integer","minimum":1,"maximum":4},
                "query":{"type":"string","minLength":1,"maxLength":180},
                "kind":{"type":"string","enum":["movie","episode"]},
                "genre":{"type":"string","minLength":1,"maxLength":80},
                "enrich":{"type":"boolean"},
                "after":{"type":"string","description":"Inclusive UTC date YYYY-MM-DD"},
                "before":{"type":"string","description":"Inclusive UTC date YYYY-MM-DD"}}})
    } else if name == "vision_music_discovery" {
        json!({"type":"object","additionalProperties":false,"required":["query"],
            "properties":{"query":{"type":"string","minLength":1,"maxLength":180},
                "kind":{"type":"string","enum":["artist","album","song"]}}})
    } else if matches!(
        name,
        "vision_wikipedia_search"
            | "vision_wikidata_search"
            | "vision_tmdb_search"
            | "vision_tmdb_person_search"
    ) {
        json!({"type":"object","additionalProperties":false,"required":["query"],
            "properties":{"query":{"type":"string","minLength":1,"maxLength":180},
                "language":{"type":"string","enum":["en","fr","es","it","de"]}}})
    } else if name == "vision_tvdb_search" {
        json!({"type":"object","additionalProperties":false,"required":["query"],
            "properties":{"query":{"type":"string","minLength":1,"maxLength":180},
                "language":{"type":"string","enum":["en","fr","es","it","de"]},
                "kind":{"type":"string","enum":["series","movie"]}}})
    } else if name == "vision_tmdb_collection" {
        json!({"type":"object","additionalProperties":false,"required":["collectionId"],
            "properties":{"collectionId":{"type":"integer","minimum":1},
                "language":{"type":"string","enum":["en","fr","es","it","de"]}}})
    } else if name == "vision_tmdb_director" {
        json!({"type":"object","additionalProperties":false,"required":["personId"],
            "properties":{"personId":{"type":"integer","minimum":1},
                "language":{"type":"string","enum":["en","fr","es","it","de"]}}})
    } else if name == "vision_collection_audit" {
        json!({"type":"object","additionalProperties":false,"required":["name","items"],
            "properties":{"name":{"type":"string","minLength":1,"maxLength":120},
                "items":{"type":"array","minItems":1,"maxItems":100,
                    "items":{"type":"object","additionalProperties":false,
                        "required":["title","tmdbId"],
                        "properties":{"title":{"type":"string","minLength":1,"maxLength":180},
                            "tmdbId":{"type":"integer","minimum":1}}}}}})
    } else if name == "vision_catalog_compare" {
        json!({"type":"object","additionalProperties":false,"required":["items"],
            "properties":{"page":{"type":"integer","minimum":0,"maximum":499},
                "library_offset":{"type":"integer","minimum":0,"maximum":10000},
                "items":{"type":"array","minItems":1,"maxItems":40,
                "items":{"type":"object","additionalProperties":false,
                    "required":["mediaType","title","externalId"],
                    "properties":{"mediaType":{"type":"string","enum":["movie","series","container"]},
                        "title":{"type":"string","minLength":1,"maxLength":180},
                        "externalId":{"type":"integer","minimum":1}}}}}})
    } else if name == "vision_wikipedia_read" {
        json!({"type":"object","additionalProperties":false,"required":["title"],
            "properties":{"title":{"type":"string","minLength":1,"maxLength":180},
                "language":{"type":"string","enum":["en","fr","es","it","de"]}}})
    } else if name == "vision_series_details" {
        json!({"type":"object","additionalProperties":false,"required":["seriesId"],
            "properties":{"seriesId":{"type":"integer","minimum":1},
                "season":{"type":"integer","minimum":0},"offset":{"type":"integer","minimum":0}}})
    } else if name == "vision_episode_details" {
        json!({"type":"object","additionalProperties":false,"required":["seriesId","episodeId"],
            "properties":{"seriesId":{"type":"integer","minimum":1},"episodeId":{"type":"integer","minimum":1}}})
    } else if name == "vision_movie_details" {
        json!({"type":"object","additionalProperties":false,"required":["id"],
            "properties":{"id":{"type":"integer","minimum":1}}})
    } else if name == "vision_search_media" {
        json!({"type":"object","additionalProperties":false,"required":["query"],
            "properties":{"query":{"type":"string","minLength":1,"maxLength":180,"description":"Title or exact external ID: tmdb:10386, tvdb:12345, imdb:tt0129167"},
                "offset":{"type":"integer","minimum":0,"maximum":100000},
                "year":{"type":"integer","minimum":1800,"maximum":2200},
                "genre":{"type":"string","minLength":1,"maxLength":80},
                "mediaType":{"type":"string","enum":["movie","series"]}}})
    } else if name == "vision_music_search" {
        json!({"type":"object","additionalProperties":false,"required":["query"],
            "properties":{"query":{"type":"string","minLength":1,"maxLength":180}}})
    } else if name == "vision_proposal_list" {
        json!({"type":"object","additionalProperties":false,
            "properties":{"offset":{"type":"integer","minimum":0,"maximum":2000},
                "limit":{"type":"integer","minimum":1,"maximum":20},
                "status":{"type":"string","enum":["pending","approved","refused","expired","cancelled"]},
                "kind":{"type":"string","enum":["film_add","series_add","seerr_request","lidarr_artist","quality_review","storage_review","portainer_restart"]}}})
    } else if name == "vision_proposal_status" {
        json!({"type":"object","additionalProperties":false,"required":["proposalId"],
            "properties":{"proposalId":{"type":"string","minLength":32,"maxLength":32,
                "pattern":"^[0-9a-f]{32}$"}}})
    } else if name == "vision_propose" {
        json!({"type":"object","additionalProperties":false,
            "required":["kind","title","justification","consequences"],
            "properties":{"kind":{"type":"string","enum":["film_add","series_add","seerr_request","lidarr_artist","quality_review","storage_review","portainer_restart"]},
            "title":{"type":"string","maxLength":180},"justification":{"type":"string","maxLength":1000},
            "consequences":{"type":"string","maxLength":1000},
            "target":{"type":"object","additionalProperties":false,
                "required":["mediaType","externalId","source"],
                "properties":{"mediaType":{"type":"string","enum":["movie","series","artist","container"]},
                    "externalId":{"type":"integer","minimum":1},
                    "source":{"type":"string","enum":["tmdb","tvdb","lidarr","portainer"]}}}}})
    } else if name == "vision_portainer" {
        json!({"type":"object","additionalProperties":false,
            "properties":{"environment":{"type":"integer","minimum":1}}})
    } else {
        json!({"type":"object","additionalProperties":false,"properties":{}})
    }
}

#[cfg(test)]
#[path = "mcp_catalog_tests.rs"]
mod catalog_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proposal_schema_advertises_typed_identity_without_execution() {
        let props = schema("vision_propose");
        assert_eq!(props["additionalProperties"], false);
        assert_eq!(props["properties"]["target"]["additionalProperties"], false);
        assert_eq!(
            props["properties"]["target"]["required"],
            json!(["mediaType", "externalId", "source"])
        );
        assert_eq!(
            props["properties"]["target"]["properties"]["source"]["enum"],
            json!(["tmdb", "tvdb", "lidarr", "portainer"])
        );
    }

    #[test]
    fn candidate_schema_requires_source_specific_identifiers() {
        let value = schema("vision_arr_release_candidates");
        let choices = &value["oneOf"];
        assert_eq!(choices[0]["required"], json!(["movieId"]));
        assert_eq!(choices[1]["required"], json!(["seriesId", "episodeId"]));
        assert_eq!(choices[0]["properties"]["source"]["const"], "radarr");
        assert_eq!(choices[1]["properties"]["source"]["const"], "sonarr");
    }
}
