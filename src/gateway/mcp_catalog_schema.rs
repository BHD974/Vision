use super::*;

pub(in crate::gateway::mcp) fn schema(name: &str) -> Value {
    if name == "vision_public_advisory" {
        agents::advisory::delegated_schema()
    } else if name == "vision_seerr_options" {
        crate::gateway::seerr_options::schema()
    } else if name == "vision_operation_confirmation" {
        operation_confirmation::schema()
    } else if matches!(name, "vision_arr_release_candidates" | "vision_arr_queue") {
        arr_candidates::target_schema(name)
    } else if name == "vision_release_policy" {
        json!({"type":"object","additionalProperties":false,"required":["source","title"],
            "properties":{"source":{"type":"string","enum":["sonarr","radarr"]},
                "title":{"type":"string","minLength":1,"maxLength":500},
                "qualityProfileId":{"type":"integer","minimum":1}}})
    } else if name == "vision_arr_lookup" {
        arr_lookup::schema()
    } else if name == "vision_arr_profiles" {
        arr_profiles::schema()
    } else if name == "vision_release_search" {
        json!({"type":"object","additionalProperties":false,"required":["query"],
            "properties":{"query":{"type":"string","minLength":1,"maxLength":180}}})
    } else if name == "vision_arr_history" {
        json!({"type":"object","additionalProperties":false,"required":["source"],
            "properties":{"source":{"type":"string","enum":["radarr","sonarr","lidarr"]},
                "transferRef":{"type":"string","pattern":"^[a-f0-9]{64}$","description":"Requires exact movie or episode target"},
                "movieId":{"type":"integer","minimum":1,"description":"Radarr only"},
                "seriesId":{"type":"integer","minimum":1,"description":"Sonarr with episodeId"},
                "episodeId":{"type":"integer","minimum":1,"description":"Sonarr with seriesId"},
                "page":{"type":"integer","minimum":1,"maximum":200000},
                "pages":{"type":"integer","minimum":1,"maximum":4},
                "kind":{"type":"string","enum":["new","upgrade","unknown"]},
                "after":{"type":"string","description":"Inclusive local YYYY-MM-DD"},
                "before":{"type":"string","description":"Inclusive local YYYY-MM-DD"},
                "utcOffsetMinutes":{"type":"integer","minimum":-720,"maximum":840,
                    "description":"Offset of requested local date, e.g. 240 for UTC+04:00"}}})
    } else if name == "vision_unwatched_media" {
        crate::plex::global::schema()
    } else if name == "vision_libraries" {
        crate::quven::inventory::gateway_schema()
    } else if name == "vision_plex_live_catalogue" {
        crate::plex::live_catalogue::schema()
    } else if name == "vision_plex_watch_status" {
        crate::plex::watch_index_schema()
    } else if name == "vision_watch_history" {
        json!({"type":"object","additionalProperties":false,"required":["source"],
            "properties":{"source":{"type":"string","enum":["plex","quven","jellyfin"]},
                "page":{"type":"integer","minimum":0,"maximum":200000},
                "pages":{"type":"integer","minimum":1,"maximum":4,
                    "description":"Indexed and grouped history returns 50 rows per page. Follow nextPage. For recommend or series_id use pages=1."},
                "query":{"type":"string","minLength":1,"maxLength":180},
                "kind":{"type":"string","enum":["movie","episode"]},
                "genre":{"type":"string","minLength":1,"maxLength":80},
                "genres":{"type":"array","maxItems":8,"items":{"type":"string","minLength":1,"maxLength":80}},
                "genreMode":{"type":"string","enum":["all","any"],"default":"all","description":"Match all requested genre labels (AND) or any requested label (OR), including genre and genres; unknown evidence never matches"},
                "enrich":{"type":"boolean"},
                "indexed":{"type":"boolean","description":"Search previously indexed personal events instead of scanning source pages"},
                "resume":{"type":"boolean","description":"Resume the persisted source scan cursor"},
                "group":{"type":"boolean","description":"Group indexed events by confirmed catalogue media identity; report completion evidence separately"},
                "combined":{"type":"boolean","description":"Use group=true for grouped indexes or indexed=true without group, enrich or resume for a local timeline across sources. Unknown times last."},
                "recommend":{"type":"boolean","description":"Rank generic Seerr discovery results locally using personal genre evidence; requires group=true"},
                "series_id":{"type":"integer","minimum":1,"description":"Compare grouped personal evidence with this Sonarr series ID; requires group=true"},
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
    } else if matches!(name, "vision_tmdb_director" | "vision_tmdb_actor") {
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
    } else if name == "vision_quality_inventory" {
        let evidence = json!({"type":"string","enum":["present","absent","unknown"]});
        json!({"type":"object","additionalProperties":false,"properties":{
            "offset":{"type":"integer","minimum":0},"source":{"type":"string","enum":["radarr","sonarr"]},
            "seriesId":{"type":"integer","minimum":1},"seriesOffset":{"type":"integer","minimum":0},
            "codec":{"type":"string","enum":["av1","nonAv1","unknown"]},
            "french":evidence,"multi":evidence,"vff":evidence,"vfq":evidence,"originalVersion":evidence,
            "language":{"type":"string","enum":["fr","en","ja","es","de","it","ko","zh"]},
            "minScore":{"type":"integer","minimum":0,"maximum":100},"maxScore":{"type":"integer","minimum":0,"maximum":100},
            "objective":{"type":"string","enum":["upgrade","satisfied","unconfigured","unknown"]}
        }})
    } else if name == "vision_movie_details" {
        json!({"type":"object","additionalProperties":false,"required":["id"],
            "properties":{"id":{"type":"integer","minimum":1}}})
    } else if name == "vision_search_media" {
        json!({"type":"object","additionalProperties":false,"required":["query"],
            "properties":{"query":{"type":"string","minLength":1,"maxLength":180,"description":"Title or exact external ID: tmdb:10386, tvdb:12345, imdb:tt0129167"},
                "offset":{"type":"integer","minimum":0,"maximum":100000},
                "year":{"type":"integer","minimum":1800,"maximum":2200},
                "genre":{"type":"string","minLength":1,"maxLength":80},
                "mediaType":{"type":"string","enum":["movie","series"]},
                "includeDetails":{"type":"boolean","description":"With explicit mediaType and offset=0, include movie technical details or series episode summary for a unique local match"},
                "season":{"type":"integer","minimum":0,"description":"Optional season filter for series details only"},
                "searchSeerr":{"type":"boolean","description":"With requests permission and explicit mediaType, search Seerr candidates only after a confirmed empty local search"},
                "seerrPage":{"type":"integer","minimum":1,"maximum":crate::seerr::MAX_PAGE,"description":"Seerr provider page, defaults to 1; requires searchSeerr=true and offset=0. Follow nextPage even on empty pages."}}})
    } else if name == "vision_music_history" {
        json!({"type":"object","additionalProperties":false,"properties":{
            "page":{"type":"integer","minimum":0,"maximum":200000},"lidarr":{"type":"boolean"},
            "pages":{"type":"integer","minimum":1,"maximum":4,"default":1},"artist":{"type":"string","maxLength":180},
            "album":{"type":"string","maxLength":180},"query":{"type":"string","maxLength":180},
            "after":{"type":"string","format":"date"},"before":{"type":"string","format":"date"}}})
    } else if name == "vision_music_discography" {
        crate::app::lidarr::albums::discography::schema()
    } else if name == "vision_music_albums" {
        crate::app::lidarr::albums::schema()
    } else if name == "vision_music_search" {
        json!({"type":"object","additionalProperties":false,"required":["query"],
            "properties":{"offset":{"type":"integer","minimum":0,"maximum":100000},"query":{"type":"string","minLength":1,"maxLength":180}}})
    } else if name == "vision_requests" {
        json!({"type":"object","additionalProperties":false,
            "properties":{"page":{"type":"integer","minimum":1,"maximum":crate::seerr::MAX_PAGE}}})
    } else if name == "vision_proposal_list" {
        json!({"type":"object","additionalProperties":false,
            "properties":{"offset":{"type":"integer","minimum":0,"maximum":2000},
                "limit":{"type":"integer","minimum":1,"maximum":20},
                "status":{"type":"string","enum":["pending","approved","refused","expired","cancelled"]},
                "kind":{"type":"string","description":"portainer_restart is a historical filter only; new Portainer proposals are retired.","enum":["film_add","series_add","seerr_request","lidarr_artist","quality_review","storage_review","portainer_restart"]}}})
    } else if name == "vision_proposal_status" {
        json!({"type":"object","additionalProperties":false,"required":["proposalId"],
            "properties":{"proposalId":{"type":"string","minLength":32,"maxLength":32,
                "pattern":"^[0-9a-f]{32}$"}}})
    } else if name == "vision_propose" {
        let mut release = arr_candidates::target_schema("vision_arr_release_candidates");
        release["required"] = json!(["source", "selectionRef"]);
        json!({"type":"object","additionalProperties":false,
            "required":["kind","title","justification","consequences"],
            "properties":{"kind":{"type":"string","enum":["film_add","series_add","seerr_request","lidarr_artist","quality_review","storage_review"]},
            "seasons":{"type":"array","minItems":1,"maxItems":100,"uniqueItems":true,
                "description":"Required only for Seerr series. Use strictly increasing season numbers.",
                "items":{"type":"integer","minimum":1,"maximum":9999}},
            "constraints":crate::gateway::release_review::schema(),
            "release":release,"title":{"type":"string","maxLength":180},"justification":{"type":"string","maxLength":1000},
            "consequences":{"type":"string","maxLength":1000},
            "target":{"type":"object","additionalProperties":false,
                "required":["mediaType","externalId","source"],
                "properties":{"mediaType":{"type":"string","pattern":"^(movie|series|artist)$"},
                    "externalId":{"type":"integer","minimum":1},
                    "source":{"type":"string","enum":["tmdb","tvdb","lidarr"]}}}}})
    } else if name == "vision_portainer" {
        portainer::schema()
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
            json!(["tmdb", "tvdb", "lidarr"])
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
