//! Explicit read-only provider lookup for new ARR media.
use super::*;
use crate::arr_client::{ArrClient, ReadErrors};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Source {
    Radarr,
    Sonarr,
    Lidarr,
}

impl Source {
    fn fields(
        self,
    ) -> (
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
    ) {
        match self {
            Self::Radarr => (
                "radarr",
                "/api/v3/movie",
                "/api/v3/movie/lookup",
                "tmdbId",
                "title",
            ),
            Self::Sonarr => (
                "sonarr",
                "/api/v3/series",
                "/api/v3/series/lookup",
                "tvdbId",
                "title",
            ),
            Self::Lidarr => (
                "lidarr",
                "/api/v1/artist",
                "/api/v1/artist/lookup",
                "foreignArtistId",
                "artistName",
            ),
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            Self::Radarr => "tmdb",
            Self::Sonarr => "tvdb",
            Self::Lidarr => "lidarr",
        }
    }

    fn canonical(self, value: &str) -> Option<String> {
        match self {
            Self::Lidarr => crate::domain::music_rank::normalized_id(value),
            _ => value
                .parse::<u64>()
                .ok()
                .filter(|id| *id > 0 && id.to_string() == value)
                .map(|id| id.to_string()),
        }
    }

    fn identity(self, item: &Value) -> Option<String> {
        let field = self.fields().3;
        match self {
            Self::Lidarr => self.canonical(item[field].as_str()?),
            _ => self.canonical(&item[field].as_u64()?.to_string()),
        }
    }

    async fn settings(self, c: &Shared) -> Option<crate::models::RadarrSettings> {
        match self {
            Self::Radarr => c.settings.read().await.clone(),
            Self::Sonarr => c.sonarr.read().await.clone(),
            Self::Lidarr => c.lidarr.read().await.clone(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Args {
    source: Source,
    query: String,
    #[serde(default)]
    offset: usize,
}

pub(super) fn schema() -> Value {
    json!({"type":"object","additionalProperties":false,"required":["source","query"],
        "properties":{"source":{"type":"string","enum":["radarr","sonarr","lidarr"]},
            "query":{"type":"string","minLength":1,"maxLength":180,"description":"Title or canonical tmdb:, tvdb: or lidarr: ID for the selected source"},
            "offset":{"type":"integer","minimum":0,"maximum":10000}}})
}

pub(super) fn parse(value: Value) -> Option<Args> {
    let mut args: Args = serde_json::from_value(value).ok()?;
    args.query = args.query.trim().to_owned();
    if args.query.is_empty()
        || args.query.chars().count() > 180
        || args.query.chars().any(char::is_control)
        || args.offset > 10_000
    {
        return None;
    }
    if let Some((prefix, id)) = args.query.split_once(':').filter(|(prefix, _)| {
        matches!(*prefix, "tmdb" | "tvdb" | "lidarr" | "musicbrainz" | "imdb")
    }) {
        if prefix != args.source.prefix() {
            return None;
        }
        args.query = format!("{prefix}:{}", args.source.canonical(id)?);
    }
    Some(args)
}

fn safe_text(value: &Value, max: usize) -> Option<&str> {
    let text = value.as_str()?;
    (!text.trim().is_empty() && text.len() <= max && !text.chars().any(char::is_control))
        .then_some(text)
}

// An incomplete, malformed or non-unique catalog cannot prove absence.
fn inventory(source: Source, rows: &[Value]) -> Option<HashMap<String, u64>> {
    let mut local = HashSet::new();
    let mut external = HashMap::new();
    for row in rows {
        let id = row["id"].as_u64().filter(|id| *id > 0)?;
        if !local.insert(id) || external.insert(source.identity(row)?, id).is_some() {
            return None;
        }
    }
    Some(external)
}

fn project(args: &Args, rows: &[Value], local: Option<&HashMap<String, u64>>) -> Option<Value> {
    if rows.len() > 10_000 {
        return None;
    }
    let source = args.source;
    let (name, _, _, field, title_field) = source.fields();
    let expected = args.query.strip_prefix(&format!("{}:", source.prefix()));
    let mut seen = HashSet::new();
    let mut matches = Vec::new();
    for row in rows {
        let id = source.identity(row)?;
        if expected.is_some_and(|expected| expected != id) {
            continue;
        }
        let title = safe_text(&row[title_field], 512)?;
        if !seen.insert(id.clone()) {
            return None;
        }
        let local_id = local.and_then(|items| items.get(&id)).copied();
        let membership = match (local, local_id) {
            (Some(_), Some(_)) => "present",
            (Some(_), None) => "absent",
            _ => "unknown",
        };
        let mut item = json!({"title":title,"canonicalId":id,"localId":local_id,
            "localMembership":membership,"year":row["year"].as_u64().filter(|y| (1800..=2200).contains(y)),
            "disambiguation":safe_text(&row["disambiguation"],200)});
        item[field] = match source {
            Source::Lidarr => json!(id),
            _ => json!(row[field].as_u64()),
        };
        if let Some(seasons) = row["seasons"].as_array() {
            let numbers: Option<Vec<_>> = seasons
                .iter()
                .map(|season| season["seasonNumber"].as_u64())
                .collect();
            item["seasonNumbers"] = json!(numbers.filter(|numbers| {
                numbers.len() <= 200
                    && numbers.iter().collect::<HashSet<_>>().len() == numbers.len()
            }));
        }
        matches.push(item);
    }
    let total = matches.len();
    let page: Vec<_> = matches.into_iter().skip(args.offset).take(20).collect();
    let next = args.offset.saturating_add(page.len());
    Some(
        json!({"source":name,"availability":"confirmed","localCatalogVerified":local.is_some(),
        "matches":page,"total":total,"offset":args.offset,"nextOffset":(next < total).then_some(next),
        "requiresDisambiguation":total > 1,"readOnly":true,"executionAllowed":false,
        "fileAvailabilityEstablished":false}),
    )
}

const ERRORS: ReadErrors = ReadErrors {
    transport: "ARR lookup unavailable",
    status: "ARR lookup rejected",
    json: "ARR lookup invalid",
};

async fn fetch(c: &Shared, args: &Args, settings: &crate::models::RadarrSettings) -> Option<Value> {
    let (_, catalog, lookup, _, _) = args.source.fields();
    let client = ArrClient::new(settings, c.network_policy).await.ok()?;
    let query = [("term", args.query.as_str())];
    let (candidates, local) = tokio::join!(
        client.get_json_with_text_query::<Vec<Value>>(lookup, &query, ERRORS),
        client.get_json::<Vec<Value>>(catalog, ERRORS),
    );
    let local = local.ok().and_then(|rows| inventory(args.source, &rows));
    project(args, &candidates.ok()?, local.as_ref())
}

pub(super) async fn read(c: Shared, args: Args) -> Value {
    let name = args.source.fields().0;
    let unavailable = json!({"source":name,"availability":"unavailable","matches":[],
        "localCatalogVerified":false,"readOnly":true,"executionAllowed":false});
    let Some(settings) = args.source.settings(&c).await else {
        return unavailable;
    };
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(25),
        fetch(&c, &args, &settings),
    )
    .await
    .ok()
    .flatten();
    let unchanged =
        args.source.settings(&c).await.is_some_and(|current| {
            current.url == settings.url && current.api_key == settings.api_key
        });
    if unchanged {
        result.unwrap_or(unavailable)
    } else {
        unavailable
    }
}

#[cfg(test)]
#[path = "mcp_arr_lookup_tests.rs"]
mod tests;
