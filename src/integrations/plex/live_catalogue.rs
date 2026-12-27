//! Direct, bounded catalogue reads without a personal or global index.
use super::client::Reader;
use super::history_ids::{external_ids, media_id};
use super::watch_status::metadata::valid_label;
use super::*;
use std::collections::BTreeSet;
use std::sync::atomic::Ordering;

#[path = "live_batch.rs"]
pub(super) mod batch;
#[path = "live_children.rs"]
pub(super) mod children;

const PAGE: u64 = 50;
const MAX_OFFSET: u64 = 10_000_000;
const MAX_PAGES: u64 = 2;

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Operation {
    Server,
    Libraries,
    Collections,
    Search,
    Inventory,
    Children,
    Details,
    DetailsBatch,
    RecentlyAdded,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Args {
    operation: Operation,
    section: Option<u64>,
    rating_key: Option<u64>,
    rating_keys: Option<Vec<u64>>,
    query: Option<String>,
    offset: Option<u64>,
    pages: Option<u64>,
}

impl Args {
    fn valid(&self) -> bool {
        if self.section == Some(0)
            || self.rating_key == Some(0)
            || self.offset.is_some_and(|n| n > MAX_OFFSET)
            || self.pages.is_some_and(|n| !(1..=MAX_PAGES).contains(&n))
            || self.query.as_ref().is_some_and(|q| !valid_label(q, 180))
        {
            return false;
        }
        if self.operation == Operation::DetailsBatch {
            return self.section.is_some()
                && self.rating_key.is_none()
                && self.query.is_none()
                && self.offset.is_none()
                && self.pages.is_none()
                && self.rating_keys.as_deref().is_some_and(batch::valid);
        }
        if self.rating_keys.is_some() {
            return false;
        }
        let section = self.section.is_some();
        let item = self.rating_key.is_some();
        let query = self.query.is_some();
        let pagination = self.offset.is_some() || self.pages.is_some();
        match self.operation {
            Operation::Server | Operation::Libraries => !section && !item && !query && !pagination,
            Operation::Collections => section && !item && !query,
            Operation::Search => section && !item && query,
            Operation::Inventory => section && !item && !query,
            Operation::Children => section && item && !query,
            Operation::Details => section && item && !query && !pagination,
            Operation::DetailsBatch => false,
            Operation::RecentlyAdded => !section && !item && !query,
        }
    }

    fn path(&self, offset: u64) -> String {
        let section = self.section.unwrap_or_default();
        let id = self.rating_key.unwrap_or_default();
        let mut path = match self.operation {
            Operation::Server => return "/".into(),
            Operation::Libraries => return "/library/sections".into(),
            Operation::Collections => format!("/library/sections/{section}/collections"),
            Operation::Search | Operation::Inventory => format!("/library/sections/{section}/all"),
            Operation::Children => format!("/library/metadata/{id}/children"),
            Operation::Details => return format!("/library/metadata/{id}?includeGuids=1"),
            Operation::DetailsBatch => {
                return batch::path(self.rating_keys.as_deref().unwrap_or_default())
            }
            Operation::RecentlyAdded => "/library/recentlyAdded".into(),
        };
        let mut params = url::form_urlencoded::Serializer::new(String::new());
        params.append_pair("X-Plex-Container-Start", &offset.to_string());
        params.append_pair("X-Plex-Container-Size", &PAGE.to_string());
        params.append_pair("includeGuids", "1");
        if let Some(query) = &self.query {
            params.append_pair("title", query.trim());
        }
        path.push('?');
        path.push_str(&params.finish());
        path
    }
}

/// Describes the fixed Plex read operations and their argument bounds.
pub(crate) fn schema() -> Value {
    json!({"type":"object","additionalProperties":false,"required":["operation"],
    "properties":{
        "operation":{"type":"string","enum":["server","libraries","collections","search","inventory","children","details","detailsBatch","recentlyAdded"]},
        "section":{"type":"integer","minimum":1,"description":"Required for collections, search, inventory, children and details"},
        "ratingKey":{"type":"integer","minimum":1,"description":"Exact item or parent; children and details only"},
        "ratingKeys":{"type":"array","minItems":1,"maxItems":batch::MAX_KEYS,"uniqueItems":true,
            "items":{"type":"integer","minimum":1},"description":"Exact IDs from the same section; detailsBatch only."},
        "query":{"type":"string","minLength":1,"maxLength":180,"description":"Title search only"},
        "offset":{"type":"integer","minimum":0,"maximum":MAX_OFFSET},
        "pages":{"type":"integer","minimum":1,"maximum":MAX_PAGES,"default":MAX_PAGES}
    }})
}

fn number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

fn label(row: &Value, key: &str) -> Option<String> {
    row[key]
        .as_str()
        .filter(|s| valid_label(s, 512))
        .map(str::to_owned)
}

fn item(row: &Value, section: Option<u64>, detailed: bool) -> Option<Value> {
    let id = media_id(row)?;
    let kind = row["type"].as_str().filter(|kind| {
        matches!(
            *kind,
            "movie" | "show" | "season" | "episode" | "artist" | "album" | "track" | "collection"
        )
    })?;
    let season_number = match kind {
        "season" => number(&row["index"]),
        "episode" => number(&row["parentIndex"]),
        _ => None,
    };
    let mut result = json!({
        "ratingKey":id,"section":section,"type":kind,"title":label(row,"title"),
        "edition":super::movie_edition(row),"durationMs":row["duration"].as_u64(),
        "childCount":row["childCount"].as_u64(),"leafCount":row["leafCount"].as_u64(),
        "parentRatingKey":number(&row["parentRatingKey"]),
        "grandparentRatingKey":number(&row["grandparentRatingKey"]),
        "year":row["year"].as_u64(),"addedAt":row["addedAt"].as_u64(),
        "series":label(row,"grandparentTitle"),"parent":label(row,"parentTitle"),
        "seasonNumber":season_number,"index":number(&row["index"]),
        "studio":label(row,"studio"),"genres":super::watch_status::metadata::live_genres(row),
        "genreSource":if detailed {"plexExactMetadata"} else {"plexInventory"},
        "externalIds":external_ids(row),
        "collections":super::live_details::tags(row,"Collection")
    });
    if detailed {
        result["details"] = super::live_details::project(row);
    }
    Some(result)
}

fn section_for(container: &Value, row: &Value, expected: Option<u64>) -> Option<Option<u64>> {
    let mut section = expected;
    let mut verified = false;
    for value in [
        container.get("librarySectionID"),
        row.get("librarySectionID"),
    ]
    .into_iter()
    .flatten()
    {
        let id = number(value).filter(|n| *n > 0)?;
        if section.is_some_and(|old| old != id) {
            return None;
        }
        section = Some(id);
        verified = true;
    }
    if expected.is_some() && !verified {
        return None;
    }
    Some(section)
}

fn project_page(raw: &Value, args: &Args, offset: u64) -> Option<(Vec<Value>, Option<u64>)> {
    let container = raw.get("MediaContainer")?;
    let rows = match container["Metadata"].as_array() {
        Some(rows) => rows.as_slice(),
        None if container["size"] == 0 && container["Metadata"].is_null() => &[],
        None => return None,
    };
    let size = rows.len() as u64;
    let total = container["totalSize"].as_u64();
    let end = offset.checked_add(size)?;
    if size > PAGE
        || container["size"].as_u64() != Some(size)
        || container
            .get("offset")
            .is_some_and(|v| v.as_u64() != Some(offset))
        || total.is_some_and(|n| end > n || (size == 0 && end < n))
    {
        return None;
    }
    let detailed = args.operation == Operation::Details;
    if detailed && size != 1 {
        return None;
    }
    let mut projected = Vec::new();
    for row in rows {
        let section = section_for(container, row, args.section)?;
        if detailed && number(&row["ratingKey"]) != args.rating_key {
            return None;
        }
        projected.push(item(row, section, detailed)?);
    }
    Some((projected, total))
}

fn unavailable(reason: &str) -> Value {
    json!({"source":"plexLive","availability":"unavailable","reason":reason,
        "readOnly":true,"persisted":false,"items":[],"absenceProvesMissing":false})
}

async fn read(c: &Shared, args: &Args) -> Result<Value, ApiError> {
    let invalid = || error(StatusCode::BAD_GATEWAY, "Catalogue Plex invalide");
    let settings = c.plex.read().await.clone().ok_or_else(invalid)?;
    let reader = Reader::new(&settings, c.network_policy)
        .await
        .ok_or_else(invalid)?;
    if args.operation == Operation::DetailsBatch {
        return batch::read(
            &reader,
            args.section.ok_or_else(invalid)?,
            args.rating_keys.as_deref().ok_or_else(invalid)?,
        )
        .await;
    }
    if args.operation == Operation::Children {
        return children::read(
            &reader,
            args.section.ok_or_else(invalid)?,
            args.rating_key.ok_or_else(invalid)?,
            args.offset.unwrap_or_default(),
            args.pages.unwrap_or(MAX_PAGES),
            children::ChildMode::Catalogue,
        )
        .await;
    }
    if args.operation == Operation::Server {
        let raw = reader.page(&args.path(0)).await?;
        let server = raw.get("MediaContainer").ok_or_else(invalid)?;
        let version = label(server, "version").ok_or_else(invalid)?;
        return Ok(json!({"source":"plexLive","availability":"available",
            "server":{"name":label(server,"friendlyName"),"version":version,
                "platform":label(server,"platform"),"claimed":server["claimed"].as_bool()},
            "readOnly":true,"persisted":false,"providerRequests":1}));
    }
    if args.operation == Operation::Libraries {
        let raw = reader.page(&args.path(0)).await?;
        let libraries = super::catalog::libraries(&raw)?;
        let rows = libraries.as_array().ok_or_else(invalid)?;
        let mut seen = BTreeSet::new();
        let mut result = Vec::new();
        for row in rows {
            let id = number(&row["id"]).filter(|n| *n > 0).ok_or_else(invalid)?;
            if !seen.insert(id) {
                return Err(invalid());
            }
            result.push(json!({"section":id,"title":label(row,"title"),"type":label(row,"type")}));
        }
        return Ok(
            json!({"source":"plexLive","availability":"available","libraries":result,
            "readOnly":true,"persisted":false,"providerRequests":1}),
        );
    }
    let mut offset = args.offset.unwrap_or_default();
    let start = offset;
    let mut items = Vec::new();
    let mut ids = BTreeSet::new();
    let mut total = None;
    let mut next = None;
    let mut requests = 0;
    let limit = if args.operation == Operation::Details {
        1
    } else {
        args.pages.unwrap_or(MAX_PAGES)
    };
    for _ in 0..limit {
        let raw = reader.page(&args.path(offset)).await?;
        let (page, observed_total) = project_page(&raw, args, offset).ok_or_else(invalid)?;
        if requests > 0 && total != observed_total {
            return Err(invalid());
        }
        requests += 1;
        total = observed_total;
        let size = page.len() as u64;
        for row in page {
            let id = row["ratingKey"].as_str().ok_or_else(invalid)?;
            if !ids.insert(id.to_owned()) {
                return Err(invalid());
            }
            items.push(row);
        }
        offset += size;
        let more =
            args.operation != Operation::Details && total.map_or(size == PAGE, |n| offset < n);
        next = more.then_some(offset);
        if !more || offset > MAX_OFFSET {
            break;
        }
    }
    Ok(
        json!({"source":"plexLive","availability":"available","items":items,
        "offset":start,"total":total,"nextOffset":next.filter(|n| *n <= MAX_OFFSET),
        "pageLimitReached":next.is_some_and(|n| n > MAX_OFFSET),
        "providerRequests":requests,"readOnly":true,"persisted":false,
        "snapshotAtomic":false,"absenceProvesMissing":false}),
    )
}

/// Maps internal evidence failures to stable, redacted Gateway diagnostics.
pub(super) fn reason(code: StatusCode) -> &'static str {
    match code {
        StatusCode::CONFLICT => "identityConflict",
        StatusCode::MISDIRECTED_REQUEST => "sectionMismatch",
        StatusCode::RANGE_NOT_SATISFIABLE => "offsetMismatch",
        StatusCode::FAILED_DEPENDENCY => "memberCountMismatch",
        StatusCode::PRECONDITION_FAILED => "insufficientEvidence",
        StatusCode::UNPROCESSABLE_ENTITY => "invalidStructure",
        StatusCode::FORBIDDEN => "providerRefused",
        StatusCode::GATEWAY_TIMEOUT => "providerTimeout",
        _ => "providerUnavailable",
    }
}

/// Executes only fixed live Plex reads, never an arbitrary provider path.
pub(crate) async fn run(c: &Shared, input: Value) -> Option<Value> {
    let args: Args = serde_json::from_value(input).ok()?;
    if !args.valid() {
        return None;
    }
    let revision = c.gateway.playback_revision.load(Ordering::SeqCst);
    let response = tokio::time::timeout(std::time::Duration::from_secs(12), read(c, &args)).await;
    if c.gateway.playback_revision.load(Ordering::SeqCst) != revision {
        return Some(unavailable("connectionChanged"));
    }
    Some(match response {
        Ok(Ok(mut value)) => {
            value["observedAtUnix"] = json!(crate::security::session::now());
            value
        }
        Ok(Err((StatusCode::TOO_MANY_REQUESTS, _))) => unavailable("providerRateLimited"),
        Ok(Err((code, body))) => {
            let mut result = unavailable(reason(code));
            if let Some(evidence) = children::mismatch_evidence(code, &body.0) {
                result["memberCountEvidence"] = evidence;
                result["membersComplete"] = json!(false);
            }
            result
        }
        Err(_) => unavailable("providerTimeout"),
    })
}
