//! Read-only collection inventory audit. Entries must be supplied with canonical IDs.
use super::*;
use serde::Deserialize;
use std::collections::HashSet;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Entry {
    title: String,
    tmdb_id: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Args {
    name: String,
    items: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct TmdbArgs {
    pub(super) collection_id: u64,
    pub(super) language: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct DirectorArgs {
    person_id: u64,
    language: Option<String>,
}

pub(super) async fn dispatch(c: Shared, name: &str, value: Value) -> Result<Value, ()> {
    match name {
        "vision_tmdb_collection" => {
            let args = tmdb_args(value).ok_or(())?;
            Ok(inspect_tmdb(c, args.collection_id, args.language).await)
        }
        "vision_tmdb_director" => {
            let args = director_args(value).ok_or(())?;
            Ok(inspect_director(c, args.person_id, args.language).await)
        }
        "vision_collection_audit" => {
            let args = parse(value).ok_or(())?;
            Ok(inspect(c, args).await)
        }
        _ => Err(()),
    }
}

fn director_args(value: Value) -> Option<DirectorArgs> {
    let args: DirectorArgs = serde_json::from_value(value).ok()?;
    (args.person_id > 0 && web::language(args.language.as_deref()).is_some()).then_some(args)
}

pub(super) fn tmdb_args(value: Value) -> Option<TmdbArgs> {
    let args: TmdbArgs = serde_json::from_value(value).ok()?;
    (args.collection_id > 0 && web::language(args.language.as_deref()).is_some()).then_some(args)
}

pub(super) fn parse(value: Value) -> Option<Args> {
    let args: Args = serde_json::from_value(value).ok()?;
    if args.name.trim().is_empty()
        || args.name.chars().count() > 120
        || args.name.chars().any(char::is_control)
        || args.items.is_empty()
        || args.items.len() > 100
    {
        return None;
    }
    let mut ids = HashSet::new();
    if args.items.iter().any(|entry| {
        entry.tmdb_id == 0
            || !ids.insert(entry.tmdb_id)
            || entry.title.trim().is_empty()
            || entry.title.chars().count() > 180
            || entry.title.chars().any(char::is_control)
    }) {
        return None;
    }
    Some(args)
}

fn safe_local_text(value: &Value, limit: usize) -> Option<String> {
    value
        .as_str()
        .filter(|text| !text.chars().any(char::is_control))
        .map(|text| text.chars().take(limit).collect())
}

pub(super) fn project(args: &Args, catalog: Option<&Value>) -> Value {
    let movies = catalog
        .filter(|value| value["error"].is_null())
        .and_then(|value| value["movies"].as_array());
    let mut index: std::collections::HashMap<u64, Vec<&Value>> = std::collections::HashMap::new();
    if let Some(movies) = movies {
        for movie in movies {
            if let Some(id) = movie["tmdbId"].as_u64().filter(|id| *id > 0) {
                let matches = index.entry(id).or_default();
                if matches.len() < 2 {
                    matches.push(movie);
                }
            }
        }
    }
    let mut present = 0;
    let mut tracked_without_file = 0;
    let mut unknown_file_status = 0;
    let mut not_tracked = 0;
    let mut ambiguous = 0;
    let results: Vec<Value> = args
        .items
        .iter()
        .map(|requested| {
            let matches = movies.map(|_| {
                index
                    .get(&requested.tmdb_id)
                    .map(Vec::as_slice)
                    .unwrap_or(&[])
            });
            let (status, movie) = match matches {
                None => ("sourceUnavailable", None),
                Some([movie]) => match movie["hasFile"].as_bool() {
                    Some(true) => {
                        present += 1;
                        ("filePresentInRadarr", Some(*movie))
                    }
                    Some(false) => {
                        tracked_without_file += 1;
                        ("trackedWithoutFileInRadarr", Some(*movie))
                    }
                    None => {
                        unknown_file_status += 1;
                        ("fileStatusUnknownInRadarr", Some(*movie))
                    }
                },
                Some([]) => {
                    not_tracked += 1;
                    ("notTrackedInRadarr", None)
                }
                _ => {
                    ambiguous += 1;
                    ("ambiguousExternalId", None)
                }
            };
            json!({"requestedTitle":requested.title,"tmdbId":requested.tmdb_id,
            "status":status,"localTitle":movie.and_then(|entry| safe_local_text(&entry["title"], 180)),
            "radarrId":movie.and_then(|entry| entry["id"].as_u64()),
            "quality":movie.and_then(|entry| safe_local_text(&entry["quality"], 100)),
            "videoCodec":movie.and_then(|entry| safe_local_text(&entry["videoCodec"], 40))})
        })
        .collect();
    json!({"readOnly":true,"collectionName":args.name,"source":"radarr",
        "availability":if movies.is_some() {"confirmed"} else {"unavailable"},
        "requestedItems":args.items.len(),"results":results,
        "counts":{"withFile":present,"trackedWithoutFile":tracked_without_file,
            "fileStatusUnknown":unknown_file_status,"notTracked":not_tracked,
            "ambiguousExternalId":ambiguous,
            "unverified":unknown_file_status + ambiguous
                + if movies.is_some() {0} else {args.items.len()}},
        "scope":"callerSuppliedTmdbIds","canonicalCollectionVerified":false,
        "providedListExhaustive":false,"globalMediaAbsenceEstablished":false,
        "requiresExternalSourceVerification":true})
}

fn resolved_name(value: &Value, id: u64, kind: &str) -> String {
    value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| format!("TMDb {kind} #{id}"))
}

async fn inspect_director(c: Shared, id: u64, language: Option<String>) -> Value {
    let membership = director::resolve(&c, id, language.as_deref()).await;
    if membership["membershipVerified"] != true {
        return json!({"availability":membership["availability"],"membership":membership,
            "audit":null,"readOnly":true});
    }
    let name = resolved_name(&membership["personName"], id, "person");
    let args = json!({"name":name,"items":membership["items"]});
    let Some(args) = parse(args) else {
        return json!({"availability":"incomplete","membership":membership,
            "audit":null,"readOnly":true});
    };
    let audit = inspect(c, args).await;
    json!({"availability":if audit["availability"]=="confirmed" {"confirmed"} else {"partial"},
        "membership":membership,"audit":audit,"readOnly":true,
        "globalMediaAbsenceEstablished":false})
}

pub(super) async fn inspect_tmdb(c: Shared, id: u64, language: Option<String>) -> Value {
    let membership = tmdb_collection::resolve(&c, id, language.as_deref()).await;
    if membership["membershipVerified"] != true {
        return json!({"availability":membership["availability"],"membership":membership,
            "audit":null,"readOnly":true});
    }
    let Some(items) = membership["items"].as_array() else {
        return json!({"availability":"unavailable","membership":membership,
            "audit":null,"readOnly":true});
    };
    let name = resolved_name(&membership["collectionName"], id, "collection");
    let args = json!({"name":name,"items":items});
    let Some(args) = parse(args) else {
        return json!({"availability":"unavailable","membership":membership,
            "audit":null,"readOnly":true});
    };
    let audit = inspect(c, args).await;
    json!({"availability":if audit["availability"]=="confirmed" {"confirmed"} else {"partial"},
        "membership":membership,"audit":audit,"readOnly":true,
        "globalMediaAbsenceEstablished":false})
}

pub(super) async fn inspect(c: Shared, args: Args) -> Value {
    let catalog = tokio::time::timeout(
        std::time::Duration::from_secs(12),
        crate::radarr_catalog::radarr_movies(State(c)),
    )
    .await
    .ok()
    .and_then(Result::ok)
    .map(|Json(value)| value);
    project(&args, catalog.as_ref())
}

#[cfg(test)]
#[path = "mcp_collections_tests.rs"]
mod tests;
