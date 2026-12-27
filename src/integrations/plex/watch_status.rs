//! Bounded current-state evidence, independent of playback history.
use super::client::Reader;
use super::history_ids::media_id;
use super::personal_accounts::{unique_owner, OWNER_ACCOUNT};
use super::*;
use std::collections::BTreeSet;
use std::sync::atomic::Ordering;

#[path = "watch_live.rs"]
mod live;
#[path = "watch_live_list.rs"]
mod live_list;
#[path = "watch_metadata.rs"]
pub(super) mod metadata;
#[path = "watch_tv.rs"]
mod tv;

const PAGE: u64 = 50;
const MAX_OFFSET: u64 = 10_000_000;

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Filter {
    #[default]
    All,
    Watched,
    Unwatched,
}

impl Filter {
    fn query(self) -> &'static str {
        match self {
            Self::All => "",
            Self::Watched => "&unwatched=0",
            Self::Unwatched => "&unwatched=1",
        }
    }

    fn consistent(self, count: Option<u64>) -> bool {
        match (self, count) {
            (Self::Watched, Some(0)) => false,
            (Self::Unwatched, Some(n)) if n > 0 => false,
            _ => true,
        }
    }
}

fn invalid() -> ApiError {
    error(StatusCode::BAD_GATEWAY, "Preuves Plex invalides")
}

fn unavailable() -> ApiError {
    error(
        StatusCode::SERVICE_UNAVAILABLE,
        "Identité Plex non vérifiée",
    )
}

fn supports_filter(raw: &Value) -> bool {
    raw.pointer("/MediaContainer/Directory")
        .and_then(Value::as_array)
        .is_some_and(|rows| {
            rows.iter()
                .any(|row| row["filter"] == "unwatched" && row["filterType"] == "boolean")
        })
}

fn numeric_field(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

fn project(raw: &Value, section: u64, offset: u64, filter: Filter) -> Result<Value, ApiError> {
    let c = &raw["MediaContainer"];
    let rows = match c["Metadata"].as_array() {
        Some(rows) => rows.as_slice(),
        None if c["size"] == 0 && c["Metadata"].is_null() => &[],
        None => return Err(invalid()),
    };
    let size = rows.len() as u64;
    let total = c["totalSize"].as_u64().ok_or_else(invalid)?;
    let end = offset.checked_add(size).ok_or_else(invalid)?;
    if size > PAGE
        || c["size"].as_u64() != Some(size)
        || c["offset"].as_u64() != Some(offset)
        || end > total
        || (size == 0 && end < total)
        || numeric_field(&c["librarySectionID"]) != Some(section)
    {
        return Err(invalid());
    }
    let mut ids = BTreeSet::new();
    let mut items = Vec::new();
    for row in rows {
        let id = media_id(row).ok_or_else(invalid)?;
        let wrong_section = row
            .get("librarySectionID")
            .is_some_and(|id| numeric_field(id) != Some(section));
        if wrong_section || row["type"] != "movie" || !ids.insert(id.clone()) {
            return Err(invalid());
        }
        let count = row
            .get("viewCount")
            .map(|value| numeric_field(value).ok_or_else(invalid))
            .transpose()?;
        if !filter.consistent(count) {
            return Err(invalid());
        }
        let mut item = json!({"id":id,"viewCount":count});
        if matches!(filter, Filter::All) {
            item["metadata"] = json!(metadata::Movie::project(row));
        }
        items.push(item);
    }
    Ok(json!({
        "source":"plexCurrentFilter","filter":filter,"section":section,
        "offset":offset,"total":total,"items":items,
        "nextOffset":if end<total {Some(end)} else {None},
        "completePage":true,"snapshotComplete":false,
        "absenceProvesUnwatched":false,"historyIndependent":true
    }))
}

async fn owner_server(reader: &Reader<'_>) -> Result<String, ApiError> {
    let accounts = reader.page("/accounts").await?;
    if !accounts["MediaContainer"]["Account"]
        .as_array()
        .is_some_and(|rows| unique_owner(rows))
        || !reader.owner_token_verified().await
    {
        return Err(unavailable());
    }
    let identity = reader.page("/identity").await?;
    if identity["MediaContainer"]["claimed"] != true {
        return Err(unavailable());
    }
    identity["MediaContainer"]["machineIdentifier"]
        .as_str()
        .filter(|id| !id.is_empty() && id.len() <= 256)
        .map(str::to_owned)
        .ok_or_else(unavailable)
}

async fn filter_page(
    reader: &Reader<'_>,
    section: u64,
    offset: u64,
    filter: Filter,
) -> Result<Value, ApiError> {
    let data = reader.page(&filter_path(section, offset, filter)).await?;
    project(&data, section, offset, filter)
}

fn filter_path(section: u64, offset: u64, filter: Filter) -> String {
    format!(
        "/library/sections/{section}/all?type=1&includeGuids=1&X-Plex-Container-Start={offset}&X-Plex-Container-Size={PAGE}{}",
        filter.query()
    )
}

/// Reads one verified owner-scoped movie filter page without changing Plex.
pub(crate) async fn watch_status_page(
    State(c): State<Shared>,
    Path((section, offset, filter)): Path<(u64, u64, Filter)>,
) -> Result<Json<Value>, ApiError> {
    read_verified(&c, section, ReadMode::Page(offset, filter)).await
}

/// Rejects the retired local watch-index and schedule endpoints without provider access.
pub(crate) async fn retired_watch_index() -> StatusCode {
    StatusCode::GONE
}

/// Describes the same read-only arguments for MCP and Gateway REST.
pub(crate) fn watch_index_schema() -> Value {
    let mut schema = live::schema(live_list::schema());
    schema["properties"]["collectionRatingKey"] = json!({
        "type":"integer","minimum":1,
        "description":"Exact movie collection ID. Supply section and optional offset only. Counts cover returned rows."
    });
    schema["properties"]["seriesInventory"] = json!({
        "type":"boolean","enum":[true],"description":"Live TV library pages. Supply section, optional offset and genres."
    });
    schema["properties"]["genres"] = json!({
        "type":"array","minItems":1,"maxItems":8,"uniqueItems":true,
        "items":{"type":"string","minLength":1,"maxLength":80},
        "description":"Exact genre labels, OR, only with seriesInventory. Distinct aliases accepted; inventory tags can be incomplete."
    });
    schema["properties"]["genreDetails"] = json!({
        "type":"boolean","default":false,
        "description":"seriesInventory only: exact genres for up to 20 shows per call, using batches of ten. Follow nextOffset."
    });
    schema["properties"]["parentRatingKey"] = json!({
        "type":"integer","minimum":1,
        "description":"Exact show or season parent for current child flags. Supply section and optional offset."
    });
    schema
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Collection {
    section: u64,
    collection_rating_key: u64,
    #[serde(default)]
    offset: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Hierarchy {
    section: u64,
    parent_rating_key: u64,
    #[serde(default)]
    offset: u64,
}

/// Reads current owner status through the shared scoped Gateway dispatcher.
pub(crate) async fn watch_index_tool(c: Shared, input: Value) -> Option<Value> {
    let (section, mode) = if input.get("collectionRatingKey").is_some() {
        let args: Collection = serde_json::from_value(input).ok()?;
        if args.section == 0 || args.collection_rating_key == 0 || args.offset > MAX_OFFSET {
            return None;
        }
        (args.section, ReadMode::Collection(args))
    } else if input.get("parentRatingKey").is_some() {
        let args: Hierarchy = serde_json::from_value(input).ok()?;
        if args.section == 0 || args.parent_rating_key == 0 || args.offset > MAX_OFFSET {
            return None;
        }
        (args.section, ReadMode::Hierarchy(args))
    } else if input.get("seriesInventory").is_some() {
        let args = tv::parse(input)?;
        (args.section, ReadMode::Series(args))
    } else if input.get("ratingKey").is_some() {
        let args = live::parse(input)?;
        (args.section, ReadMode::Live(args.rating_key))
    } else {
        let args = live_list::parse(input)?;
        (args.section, ReadMode::LiveList(args))
    };
    match read_verified(&c, section, mode).await {
        Ok(Json(value)) => Some(value),
        Err((code, body)) => {
            let mut result = json!({
                "availability":"unavailable","snapshotComplete":false,
                "reason":match code {
                    StatusCode::TOO_MANY_REQUESTS => "providerRateLimited",
                    StatusCode::GATEWAY_TIMEOUT => "providerTimeout",
                    StatusCode::SERVICE_UNAVAILABLE => "ownerOrProviderEvidenceUnavailable",
                    _ => super::live_catalogue::reason(code),
                },
                "items":[],"nextOffset":null,"private":true,"readOnly":true,
                "absenceProvesUnwatched":false,"historyIndependent":true,
                "establishesPlaybackEvent":false,"establishesCompletion":false,
                "establishesPreference":false,"manualOriginKnown":false
            });
            if let Some(evidence) =
                super::live_catalogue::children::mismatch_evidence(code, &body.0)
            {
                result["memberCountEvidence"] = evidence;
                result["membersComplete"] = json!(false);
            }
            Some(result)
        }
    }
}

enum ReadMode {
    Page(u64, Filter),
    Live(u64),
    Collection(Collection),
    Hierarchy(Hierarchy),
    Series(tv::Args),
    LiveList(live_list::Args),
}

async fn read_verified(c: &Shared, section: u64, mode: ReadMode) -> Result<Json<Value>, ApiError> {
    if section == 0 || matches!(mode, ReadMode::Page(offset, _) if offset > MAX_OFFSET) {
        return Err(error(StatusCode::BAD_REQUEST, "Pagination Plex invalide"));
    }
    let started = crate::security::session::now();
    let revision = c.gateway.history_revision.load(Ordering::SeqCst);
    let playback_revision = c.gateway.playback_revision.load(Ordering::SeqCst);
    let selected = crate::gateway::personal_identity::load(c).await?;
    if selected.plex_id() != Some(OWNER_ACCOUNT) {
        return Err(unavailable());
    }
    let settings = c.plex.read().await.clone().ok_or_else(unavailable)?;
    let result = tokio::time::timeout(Duration::from_secs(30), async {
        let reader = Reader::new(&settings, c.network_policy)
            .await
            .ok_or_else(unavailable)?;
        let server = owner_server(&reader).await?;
        let sections = reader.page("/library/sections").await?;
        let sections = super::catalog::libraries(&sections)?;
        let rows = sections.as_array().ok_or_else(invalid)?;
        let mut matching = rows
            .iter()
            .filter(|row| row["id"].as_str().and_then(|id| id.parse().ok()) == Some(section));
        let kind = matching
            .next()
            .and_then(|row| row["type"].as_str())
            .ok_or_else(invalid)?;
        let allowed = match &mode {
            ReadMode::Live(_) => matches!(kind, "movie" | "show"),
            ReadMode::Hierarchy(_) | ReadMode::Series(_) => kind == "show",
            ReadMode::Page(..) | ReadMode::Collection(_) | ReadMode::LiveList(_) => kind == "movie",
        };
        if matching.next().is_some() || !allowed {
            return Err(invalid());
        }
        if matches!(&mode, ReadMode::Page(..) | ReadMode::LiveList(_)) {
            let filters = reader
                .page(&format!("/library/sections/{section}/filters"))
                .await?;
            if !supports_filter(&filters) {
                return Err(invalid());
            }
        }
        let result = match mode {
            ReadMode::Page(offset, filter) => filter_page(&reader, section, offset, filter).await?,
            ReadMode::Collection(args) => {
                super::live_catalogue::children::read(
                    &reader,
                    section,
                    args.collection_rating_key,
                    args.offset,
                    2,
                    super::live_catalogue::children::ChildMode::MovieCollection,
                )
                .await?
            }
            ReadMode::Hierarchy(args) => {
                super::live_catalogue::children::read(
                    &reader,
                    section,
                    args.parent_rating_key,
                    args.offset,
                    2,
                    super::live_catalogue::children::ChildMode::TvHierarchy,
                )
                .await?
            }
            ReadMode::Series(args) => tv::read(&reader, args).await?,
            ReadMode::Live(id) => live::read(&reader, section, id, kind).await?,
            ReadMode::LiveList(args) => live_list::read(&reader, args).await?,
        };
        let identity = reader.page("/identity").await?;
        if identity["MediaContainer"]["claimed"] != true
            || identity["MediaContainer"]["machineIdentifier"].as_str() != Some(server.as_str())
        {
            return Err(unavailable());
        }
        Ok(result)
    })
    .await
    .map_err(|_| error(StatusCode::GATEWAY_TIMEOUT, "Lecture Plex expirée"))??;
    let mut result = result;
    let _guard = c.gateway.history_lock.lock().await;
    if c.gateway.history_revision.load(Ordering::SeqCst) != revision
        || c.gateway.playback_revision.load(Ordering::SeqCst) != playback_revision
    {
        return Err(unavailable());
    }
    result["observedFromUnix"] = json!(started);
    result["observedAtUnix"] = json!(started);
    result["servedAtUnix"] = json!(crate::security::session::now());
    result["ownerTokenVerified"] = json!(true);
    result["selectedAccountVerified"] = json!(true);
    result["private"] = json!(true);
    Ok(Json(result))
}

#[cfg(test)]
#[path = "watch_status_tests.rs"]
mod tests;
