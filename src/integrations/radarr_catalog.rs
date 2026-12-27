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

/// Returns the full movie inventory and storage diagnostics for the administrator.
pub(crate) async fn radarr_movies(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    catalog(c, View::Full).await
}

/// Omits storage and root discovery when the caller only needs title matches.
pub(crate) async fn search_catalog(c: Shared, details: bool) -> Result<Json<Value>, ApiError> {
    let view = if details { View::Full } else { View::Search };
    catalog(c, view).await
}

fn movie_fields(m: &Value) -> Value {
    json!({
        "id":m["id"],"tmdbId":m["tmdbId"],"imdbId":m["imdbId"],
        "originalTitle":m["originalTitle"],"title":m["title"],"sortTitle":m["sortTitle"],
        "alternateTitles":crate::arr_client::alternate_titles(m),"year":m["year"],
        "hasFile":m["hasFile"],"genres":m["genres"],"edition":m.pointer("/movieFile/edition"),
        "monitored":m["monitored"].as_bool(),"isAvailable":m["isAvailable"].as_bool(),
        "qualityProfileId":m["qualityProfileId"].as_u64().filter(|id| *id > 0),
        "minimumAvailability":m["minimumAvailability"].as_str().filter(|value|
            matches!(*value, "announced" | "inCinemas" | "released" | "preDB")),
        "status":m["status"].as_str().filter(|value|
            matches!(*value, "tba" | "announced" | "inCinemas" | "released" | "deleted")),
        "quality":m.pointer("/movieFile/quality/quality/name"),
        "audioLanguages":m.pointer("/movieFile/mediaInfo/audioLanguages"),
        "videoDynamicRange":m.pointer("/movieFile/mediaInfo/videoDynamicRange"),
        "resolution":m.pointer("/movieFile/mediaInfo/resolution"),
        "videoCodec":m.pointer("/movieFile/mediaInfo/videoCodec")
    })
}

enum View {
    Search,
    Diagnostics,
    Full,
}

/// Reads only the movie catalog for the assistant's metadata diagnosis.
pub(crate) async fn doctor_catalog(c: Shared) -> Result<Json<Value>, ApiError> {
    catalog(c, View::Diagnostics).await
}

fn diagnostic_fields(movie: &Value) -> Value {
    let mut item = movie_fields(movie);
    let file = &movie["movieFile"];
    item["size"] = file["size"].clone();
    for key in [
        "videoDynamicRangeType",
        "videoBitDepth",
        "videoBitrate",
        "audioCodec",
        "audioChannels",
        "subtitles",
    ] {
        item[key] = file["mediaInfo"][key].clone();
    }
    item
}

async fn catalog(c: Shared, view: View) -> Result<Json<Value>, ApiError> {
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
    let project: Option<fn(&Value) -> Value> = match view {
        View::Search => Some(movie_fields),
        View::Diagnostics => Some(diagnostic_fields),
        View::Full => None,
    };
    if let Some(project) = project {
        let movies: Vec<_> = items.iter().map(project).collect();
        return Ok(Json(json!({"movies":movies})));
    }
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
    let mut safe = Vec::with_capacity(items.len());
    for m in items {
        let mut item = diagnostic_fields(m);
        for key in ["originalLanguage", "overview", "runtime"] {
            item[key] = m[key].clone();
        }
        let file = &m["movieFile"];
        item["relativePath"] = file["relativePath"].clone();
        item["source"] = file["quality"]["quality"]["source"].clone();
        item["rootFolderPath"] = json!(resolve_movie_root(m, &roots));
        let poster = m["images"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|i| i["coverType"] == "poster")
            .and_then(|i| i["remoteUrl"].as_str())
            .filter(|url| url.starts_with("https://image.tmdb.org/t/p/"));
        item["poster"] = json!(poster);
        safe.push(item);
    }
    let storage = storage_domain::radarr_inventory(&safe);
    let diagnostics = storage_domain::media_doctor::inspect_radarr(&safe);
    Ok(Json(
        json!({"count":safe.len(),"movies":safe,"roots":roots,"storage":storage,"diagnostics":diagnostics}),
    ))
}
