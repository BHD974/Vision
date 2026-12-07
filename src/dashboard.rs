use super::*;
use crate::arr_client::{ArrClient, ReadErrors};

const HISTORY_PAGE_SIZE: usize = 50;

fn history_poster(media: &Value) -> Option<&str> {
    media["images"].as_array()?.iter().find_map(|image| {
        if image["coverType"] != "poster" {
            return None;
        }
        let raw = image["remoteUrl"].as_str()?;
        let url = reqwest::Url::parse(raw).ok()?;
        let approved = match url.host_str() {
            Some("image.tmdb.org") => url.path().starts_with("/t/p/"),
            Some("artworks.thetvdb.com") => true,
            _ => false,
        };
        (approved
            && url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.port().is_none()
            && url.query().is_none()
            && url.fragment().is_none())
        .then_some(raw)
    })
}

pub(crate) async fn recent_history(
    c: &Shared,
    settings: Option<RadarrSettings>,
    source: &str,
) -> Value {
    let Some(settings) = settings else {
        return json!({"source":source,"status":"unconfigured","items":[]});
    };
    let result = async {
        let client = ArrClient::new(&settings, c.network_policy).await?;
        let data: Value = client
            .get_json_with_text_query(
                "/api/v3/history",
                &[
                    ("page", "1"),
                    ("pageSize", "50"),
                    ("sortKey", "date"),
                    ("sortDirection", "descending"),
                    (if source == "Radarr" { "includeMovie" } else { "includeSeries" }, "true"),
                ],
                ReadErrors {
                    transport: "Historique inaccessible",
                    status: "Historique refusé",
                    json: "Historique invalide",
                },
            )
            .await?;
        let records = data
            .get("records")
            .and_then(Value::as_array)
            .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Historique invalide"))?;
        Ok::<Vec<Value>, ApiError>(records.iter().take(HISTORY_PAGE_SIZE).map(|r| {
            let media = if source == "Radarr" { &r["movie"] } else { &r["series"] };
            let poster = history_poster(media);
            json!({
            "mediaTitle": media["title"].as_str(), "poster": poster,
            "date": r.get("date"), "eventType": r.get("eventType"), "title": r.get("sourceTitle"),
            "movieId": r.get("movieId").and_then(Value::as_u64), "seriesId": r.get("seriesId").and_then(Value::as_u64)
        })}).collect())
    }
    .await;
    match result {
        Ok(items) => json!({"source":source,"status":"ok","items":items}),
        Err(_) => json!({"source":source,"status":"unavailable","items":[]}),
    }
}
pub(crate) async fn integration_probe(
    c: &Shared,
    settings: Option<RadarrSettings>,
    name: &str,
    api: &str,
) -> Value {
    let Some(settings) = settings else {
        return json!({"name":name,"status":"unconfigured"});
    };
    let result = async {
        let client = ArrClient::new(&settings, c.network_policy).await?;
        let data: Value = client
            .get_json(
                &format!("/api/{api}/system/status"),
                ReadErrors {
                    transport: "Service inaccessible",
                    status: "Connexion refusée",
                    json: "Réponse invalide",
                },
            )
            .await?;
        if data.get("version").and_then(Value::as_str).is_none() {
            return Err(error(StatusCode::BAD_GATEWAY, "Statut invalide"));
        }
        Ok::<(), ApiError>(())
    }
    .await;
    json!({"name":name,"status":if result.is_ok(){"connected"}else{"unavailable"}})
}
pub(crate) async fn dashboard_integrations(
    State(c): State<Shared>,
) -> Result<Json<Value>, ApiError> {
    let r = c.settings.read().await.clone();
    let s = c.sonarr.read().await.clone();
    let p = c.prowlarr.read().await.clone();
    let (r, s, p) = tokio::join!(
        integration_probe(&c, r, "radarr", "v3"),
        integration_probe(&c, s, "sonarr", "v3"),
        integration_probe(&c, p, "prowlarr", "v1")
    );
    let plex_configured = c.plex.read().await.is_some();
    let jellyfin_configured = c.jellyfin.read().await.is_some();
    let quven_configured = c.quven.read().await.is_some();
    let tdarr_configured = c.tdarr.read().await.is_some();
    let rdt_configured = c.rdt.read().await.is_some();
    let seerr_configured = c.seerr.read().await.is_some();
    let lidarr_settings = c.lidarr.read().await.clone();
    let (plex, quven, tdarr, rdt, seerr, lidarr, jellyfin) = tokio::join!(
        crate::plex::active_sessions(State(c.clone())),
        crate::quven::server(State(c.clone())),
        crate::tdarr::server(State(c.clone())),
        crate::rdt::torrents(State(c.clone())),
        crate::seerr::account(State(c.clone())),
        integration_probe(&c, lidarr_settings, "lidarr", "v1"),
        crate::jellyfin::server(State(c.clone()))
    );
    let state = |name: &str, configured: bool, ok: bool| json!({"name":name,"status":if !configured {"unconfigured"} else if ok {"connected"} else {"unavailable"}});
    Ok(Json(json!({"services":[r,s,p,
        state("plex",plex_configured,plex.is_ok()),
        state("jellyfin",jellyfin_configured,jellyfin.is_ok()),
        state("quven",quven_configured,quven.is_ok()),
        state("tdarr",tdarr_configured,tdarr.is_ok()),
        state("rdt",rdt_configured,rdt.is_ok()),
        state("seerr",seerr_configured,seerr.is_ok()),
        lidarr
    ]})))
}
pub(crate) async fn dashboard_activity(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let radarr = c.settings.read().await.clone();
    let sonarr = c.sonarr.read().await.clone();
    let (r, s) = tokio::join!(
        recent_history(&c, radarr, "Radarr"),
        recent_history(&c, sonarr, "Sonarr")
    );
    Ok(Json(json!({"sources":[r,s]})))
}

/// Protected on-demand read-only summary, with no Sonarr episode-file scan.
pub(crate) async fn intelligence_summary(
    State(c): State<Shared>,
) -> Result<Json<crate::domain::intelligence::Report>, ApiError> {
    use crate::domain::intelligence::{extend_series_report, summarize_catalogs, Availability};
    let radarr_configured = c.settings.read().await.is_some();
    let sonarr_configured = c.sonarr.read().await.is_some();
    let tdarr_configured = c.tdarr.read().await.is_some();
    let (radarr, sonarr, tdarr) = tokio::join!(
        async {
            if radarr_configured {
                radarr_movies(State(c.clone()))
                    .await
                    .ok()
                    .map(|Json(data)| data)
            } else {
                None
            }
        },
        async {
            if sonarr_configured {
                sonarr_series(State(c.clone()))
                    .await
                    .ok()
                    .map(|Json(data)| data)
            } else {
                None
            }
        },
        async {
            if tdarr_configured {
                tokio::time::timeout(
                    std::time::Duration::from_secs(8),
                    crate::tdarr::statistics(State(c.clone())),
                )
                .await
                .ok()
                .and_then(Result::ok)
                .and_then(|Json(metrics)| serde_json::to_value(metrics).ok())
            } else {
                None
            }
        }
    );
    let radarr_status = match (radarr_configured, radarr.is_some()) {
        (false, _) => Availability::Unknown,
        (true, true) => Availability::Confirmed,
        (true, false) => Availability::Unavailable,
    };
    let sonarr_status = match (sonarr_configured, sonarr.is_some()) {
        (false, _) => Availability::Unknown,
        (true, true) => Availability::Confirmed,
        (true, false) => Availability::Unavailable,
    };
    let mut report = extend_series_report(
        summarize_catalogs(radarr_status, sonarr_status, radarr.as_ref()),
        sonarr.as_ref(),
    );
    report.sources.insert(
        crate::domain::intelligence::Source::Tdarr,
        crate::domain::intelligence::tdarr_coverage(tdarr_configured, tdarr.as_ref()),
    );
    Ok(Json(report))
}

#[cfg(test)]
mod history_artwork_tests {
    use super::*;

    #[test]
    fn history_accepts_sonarr_tvdb_and_radarr_tmdb_posters() {
        for url in [
            "https://artworks.thetvdb.com/banners/posters/123.jpg",
            "https://image.tmdb.org/t/p/original/123.jpg",
        ] {
            let media = json!({"images":[{"coverType":"poster","remoteUrl":url}]});
            assert_eq!(history_poster(&media), Some(url));
        }
    }

    #[test]
    fn history_rejects_untrusted_posters_and_uses_next_valid_candidate() {
        let media = json!({"images":[
            {"coverType":"poster","remoteUrl":"https://artworks.thetvdb.com.evil.test/a"},
            {"coverType":"poster","remoteUrl":"https://artworks.thetvdb.com/a?token=secret"},
            {"coverType":"poster","remoteUrl":"https://artworks.thetvdb.com/banners/a.jpg"}
        ]});
        assert_eq!(
            history_poster(&media),
            Some("https://artworks.thetvdb.com/banners/a.jpg")
        );
        assert_eq!(history_poster(&json!({"images":[]})), None);
    }
}
