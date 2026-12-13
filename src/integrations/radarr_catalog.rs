use super::*;
#[path = "../domain/storage.rs"]
pub(crate) mod storage_domain;
use crate::arr_client::{ArrClient, ReadErrors};

pub(crate) fn resolve_movie_root(movie: &Value, roots: &[String]) -> Option<String> {
    if let Some(root) = movie
        .get("rootFolderPath")
        .and_then(Value::as_str)
        .filter(|r| !r.trim().is_empty())
    {
        return Some(root.to_owned());
    }
    let path = movie.get("path").and_then(Value::as_str)?;
    let normalize = |p: &str| {
        if p.contains('\\') || p.as_bytes().get(1) == Some(&b':') {
            p.replace('\\', "/").to_lowercase()
        } else {
            p.to_owned()
        }
    };
    let path = normalize(path);
    roots
        .iter()
        .filter(|root| {
            let normalized = normalize(root);
            let base = normalized.trim_end_matches('/');
            !normalized.is_empty()
                && (path == base
                    || path
                        .strip_prefix(base)
                        .is_some_and(|tail| tail.starts_with('/')))
        })
        .max_by_key(|root| root.len())
        .cloned()
}
pub(crate) async fn radarr_movies(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let settings = c
        .settings
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Radarr non configuré"))?;
    let client = ArrClient::new(&settings, c.network_policy).await?;
    let movies: Value = client
        .get_json(
            "/api/v3/movie",
            ReadErrors {
                transport: "Radarr inaccessible",
                status: "Radarr a refusé la requête",
                json: "Réponse Radarr invalide",
            },
        )
        .await?;
    let items = movies
        .as_array()
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Format Radarr inattendu"))?;
    let roots: Vec<String> = client
        .get_json::<Vec<Value>>(
            "/api/v3/rootfolder",
            ReadErrors {
                transport: "Radarr inaccessible",
                status: "Radarr a refusé la requête",
                json: "Réponse Radarr invalide",
            },
        )
        .await
        .unwrap_or_default()
        .iter()
        .filter_map(|r| r.get("path").and_then(Value::as_str).map(str::to_owned))
        .collect();
    let safe:Vec<Value>=items.iter().map(|m|json!({"id":m.get("id"),"tmdbId":m.get("tmdbId"),"imdbId":m.get("imdbId"),"originalTitle":m.get("originalTitle"),"title":m.get("title"),
        "originalLanguage":m.get("originalLanguage"),"sortTitle":m.get("sortTitle"),
        "alternateTitles":m.get("alternateTitles").and_then(Value::as_array).map(|titles|titles.iter().filter_map(|t|t.get("title").and_then(Value::as_str)).filter(|t|!t.trim().is_empty()).take(50).collect::<Vec<_>>()),"year":m.get("year"),"hasFile":m.get("hasFile"),"quality":m.pointer("/movieFile/quality/quality/name"),"size":m.pointer("/movieFile/size"),"videoDynamicRange":m.pointer("/movieFile/mediaInfo/videoDynamicRange"),"rootFolderPath":resolve_movie_root(m,&roots),"relativePath":m.pointer("/movieFile/relativePath"),"videoCodec":m.pointer("/movieFile/mediaInfo/videoCodec"),"videoDynamicRangeType":m.pointer("/movieFile/mediaInfo/videoDynamicRangeType"),"monitored":m.get("monitored"),"overview":m.get("overview"),"runtime":m.get("runtime"),"genres":m.get("genres"),"edition":m.pointer("/movieFile/edition"),"resolution":m.pointer("/movieFile/mediaInfo/resolution"),"videoBitDepth":m.pointer("/movieFile/mediaInfo/videoBitDepth"),"videoBitrate":m.pointer("/movieFile/mediaInfo/videoBitrate"),"audioCodec":m.pointer("/movieFile/mediaInfo/audioCodec"),"audioChannels":m.pointer("/movieFile/mediaInfo/audioChannels"),"audioLanguages":m.pointer("/movieFile/mediaInfo/audioLanguages"),"subtitles":m.pointer("/movieFile/mediaInfo/subtitles"),"source":m.pointer("/movieFile/quality/quality/source"),"poster":m.get("images").and_then(|imgs|imgs.as_array()).and_then(|imgs|imgs.iter().find(|i|i.get("coverType").and_then(Value::as_str)==Some("poster"))).and_then(|i|i.get("remoteUrl")).and_then(Value::as_str).filter(|url|url.starts_with("https://image.tmdb.org/t/p/")).map(|url|url.to_string())})).collect();
    let storage = storage_domain::radarr_inventory(&safe);
    let diagnostics = storage_domain::media_doctor::inspect_radarr(&safe);
    Ok(Json(
        json!({"count":safe.len(),"movies":safe,"roots":roots,"storage":storage,"diagnostics":diagnostics}),
    ))
}
