use super::*;

#[path = "plex/global.rs"]
pub(crate) mod global;

#[path = "plex/discovery.rs"]
mod discovery;
pub(crate) use discovery::discovery_seeds;
#[path = "plex/history_metadata.rs"]
mod history_metadata;
#[cfg(target_os = "linux")]
pub(crate) use history_metadata::cache::{validate_archived_metadata, validate_recovery_metadata};
pub(crate) use history_metadata::personal_metadata;
#[path = "plex/history_music_identity.rs"]
mod history_music_identity;
pub(crate) use history_music_identity::personal_artist_ids;

fn movie_edition(item: &Value) -> Option<&'static str> {
    if item["type"] != "movie" {
        return None;
    }
    let raw = item["editionTitle"].as_str().filter(|s| s.len() <= 64)?;
    match raw.trim().to_ascii_lowercase().as_str() {
        "director's cut" | "director’s cut" | "directors cut" => Some("directorsCut"),
        "theatrical" | "theatrical cut" | "theatrical edition" => Some("theatrical"),
        "extended" | "extended edition" | "extended cut" => Some("extended"),
        "imax" => Some("imax"),
        _ => None,
    }
}

#[path = "plex/catalog.rs"]
mod catalog;
#[path = "plex/history_art.rs"]
mod history_art;
#[path = "plex/history_ids.rs"]
mod history_ids;
#[path = "plex/live_catalogue.rs"]
pub(crate) mod live_catalogue;
#[path = "plex/watch_live_details.rs"]
mod live_details;
pub(crate) use history_art::poster;
#[path = "plex/client.rs"]
mod client;
#[path = "plex/matching.rs"]
pub(crate) mod matching;
#[path = "plex/settings.rs"]
mod settings;
#[path = "plex/statistics.rs"]
mod statistics;

pub(crate) use catalog::{
    active_sessions, children, library_inventory, overview, personal_history_page,
    playback_history, recently_added,
};
pub(crate) use matching::match_inventory;
pub(crate) use settings::{save, status, test};
pub(crate) use statistics::{collect, save_retention, statistics};

/// Enriches a read-only archive response with bounded Plex audio metadata.
pub(crate) async fn enrich_archive_history(c: &Shared, page: &mut Value) {
    let settings = c.plex.read().await.clone();
    if let Some(settings) = settings {
        history_art::enrich_audio_history(&settings, c.network_policy, page).await;
    }
}

#[cfg(test)]
use catalog::{history, inventory, libraries, sessions};
#[cfg(test)]
use client::valid_settings;
#[cfg(test)]
use matching::external_match;
#[cfg(test)]
use statistics::{count_label, record_sample, Observations};

#[path = "plex/personal_accounts.rs"]
mod personal_accounts;
pub(crate) use personal_accounts::personal_accounts;
#[path = "plex/watch_status.rs"]
mod watch_status;
pub(crate) use watch_status::{
    retired_watch_index, watch_index_schema, watch_index_tool, watch_status_page,
};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plex_observation_labels_are_bounded() {
        let mut map = std::collections::BTreeMap::new();
        count_label(&mut map, Some("Viewer"));
        count_label(&mut map, Some("Viewer"));
        count_label(&mut map, Some(&"x".repeat(257)));
        assert_eq!(map.len(), 1);
        assert_eq!(map.get("Viewer"), Some(&2));
    }
    #[test]
    fn plex_observations_count_only_playing() {
        let mut stats = Observations::default();
        record_sample(
            &mut stats,
            &json!({"sessions":[{"state":"playing","mode":"direct_play"},{"state":"paused","mode":"transcode"}]}),
            123,
        );
        assert_eq!(stats.samples, 1);
        assert_eq!(stats.playing_samples, 1);
        assert_eq!(stats.modes.get("direct_play"), Some(&1));
        assert_eq!(stats.last_sample, 123);
    }
    #[test]
    fn plex_external_match_is_conservative() {
        let item = json!({"externalIds":["tmdb://123","imdb://tt123"]});
        assert_eq!(
            external_match(&item, &[json!({"id":1,"tmdbId":123,"imdbId":"tt123"})])["status"],
            "matched"
        );
        assert_eq!(
            external_match(&item, &[json!({"id":1,"tmdbId":123,"imdbId":"tt999"})])["status"],
            "ambiguous"
        );
        assert_eq!(
            external_match(
                &item,
                &[json!({"id":1,"tmdbId":123}), json!({"id":2,"tmdbId":123})]
            )["status"],
            "ambiguous"
        );
        assert_eq!(
            external_match(&item, &[json!({"id":1,"tmdbId":999})])["status"],
            "unmatched"
        );
    }
    #[test]
    fn plex_history_projection() {
        let data = json!({"MediaContainer":{"totalSize":1,"Metadata":[{"ratingKey":"12","title":"Film","accountID":7,"viewedAt":123,"address":"private","duration":1000}]}});
        let result = history(&data, 0).unwrap();
        assert_eq!(result["items"][0]["accountId"], 7);
        assert_eq!(result["items"][0]["viewedAt"], 123);
        assert!(result["items"][0].get("duration").is_none());
        assert!(!result.to_string().contains("private"));
        assert!(result["nextOffset"].is_null());
        assert!(history(&json!({"MediaContainer":{}}), 0).is_err());
    }
    #[test]
    fn plex_inventory_projects_only_recognized_movie_editions() {
        let data = json!({"MediaContainer":{"Metadata":[
            {"type":"movie","editionTitle":"Director's Cut"},
            {"type":"movie","editionTitle":"IMAX"},
            {"type":"movie","editionTitle":"Theatrical"},
            {"type":"movie","editionTitle":"private/path","title":"Film IMAX"},
            {"type":"movie","title":"Film - Extended Edition"},
            {"type":"episode","editionTitle":"IMAX"},
            {"type":"movie","editionTitle":"Extended Edition"},
            {"type":"movie","editionTitle":"IMAX Director's Cut"}
        ]}});
        let result = inventory(&data, 0).unwrap();
        let rows = &result["items"];
        assert_eq!(rows[0]["edition"], "directorsCut");
        assert_eq!(rows[1]["edition"], "imax");
        assert_eq!(rows[2]["edition"], "theatrical");
        assert_eq!(rows[6]["edition"], "extended");
        for i in [3, 4, 5, 7] {
            assert!(rows[i]["edition"].is_null());
        }
        assert!(!result.to_string().contains("private"));
    }

    #[test]
    fn plex_inventory_projection() {
        let data = json!({"MediaContainer":{"totalSize":1,"Metadata":[{"ratingKey":"12","title":"Film","Guid":[{"id":"tmdb://123"},{"id":"other://secret"}],"Media":[{"videoCodec":"av1","Part":[{"size":100,"file":"/private/file"}]}]}]}});
        let result = inventory(&data, 0).unwrap();
        assert_eq!(result["items"][0]["externalIds"], json!(["tmdb://123"]));
        assert_eq!(result["items"][0]["media"][0]["parts"][0]["size"], 100);
        assert!(!result.to_string().contains("/private/file"));
        assert!(result["nextOffset"].is_null());
    }
    #[test]
    fn plex_sessions_projection() {
        let result = sessions(&json!({"MediaContainer":{"Metadata":[{"title":"Film","duration":100,"viewOffset":50,"User":{"title":"Viewer"},"Player":{"address":"private"},"TranscodeSession":{"videoDecision":"transcode","audioDecision":"copy"}}]}})).unwrap();
        assert_eq!(result["sessions"][0]["mode"], "transcode");
        assert_eq!(result["sessions"][0]["progress"], 50.0);
        assert!(!result.to_string().contains("private"));
        assert_eq!(
            sessions(&json!({"MediaContainer":{"size":0}})).unwrap()["sessions"],
            json!([])
        );
        assert!(sessions(&json!({"MediaContainer":{}})).is_err());
    }
    #[test]
    fn plex_library_projection_excludes_private_fields() {
        let input = json!({"MediaContainer":{"Directory":[{"key":"1","title":"Films","type":"movie","Location":[{"path":"/private"}],"token":"secret"}]}});
        assert_eq!(
            libraries(&input).unwrap(),
            json!([{"id":"1","title":"Films","type":"movie"}])
        );
        assert_eq!(
            libraries(&json!({"MediaContainer":{"size":0}})).unwrap(),
            json!([])
        );
        assert!(libraries(&json!({"MediaContainer":{"Directory":[{"key":"../bad"}]}})).is_err());
        assert!(libraries(&json!({"MediaContainer":{}})).is_err());
    }
    #[tokio::test]
    async fn plex_read_rejects_oversized_body_before_download() {
        let app = axum::Router::new().route(
            "/oversized",
            axum::routing::get(|| async {
                (
                    [(axum::http::header::CONTENT_LENGTH, "1048577")],
                    "{\"MediaContainer\":{}}",
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let settings = RadarrSettings {
            url: format!("http://{addr}"),
            api_key: "test-only".into(),
        };
        let result = client::read(&settings, "/oversized", NetworkPolicy::LoopbackTest).await;
        assert!(result.is_err());
        task.abort();
    }

    #[test]
    fn plex_settings_reject_invalid_tokens_and_urls() {
        let valid = RadarrSettings {
            url: "http://192.168.1.20:32400".into(),
            api_key: "test-token".into(),
        };
        assert!(valid_settings(&valid, NetworkPolicy::Production));
        for token in ["", "abc\nxyz", "abc xyz"] {
            assert!(!valid_settings(
                &RadarrSettings {
                    api_key: token.into(),
                    ..valid.clone()
                },
                NetworkPolicy::Production
            ));
        }
        for url in [
            "http://192.168.1.20:32400/?token=secret",
            "http://user:pass@192.168.1.20:32400",
            "file:///tmp/test",
        ] {
            assert!(!valid_settings(
                &RadarrSettings {
                    url: url.into(),
                    ..valid.clone()
                },
                NetworkPolicy::Production
            ));
        }
    }
}
