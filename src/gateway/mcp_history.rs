//! Bounded playback history with explicit source and completion uncertainty.
use super::*;
use serde::Deserialize;

#[path = "mcp_history_catalogue.rs"]
mod catalogue;
#[path = "mcp_history_utc.rs"]
pub(super) mod history_utc;
#[path = "mcp_history_music.rs"]
pub(super) mod music;
#[path = "mcp_history_quven.rs"]
mod personal_quven;
#[path = "mcp_history_projection.rs"]
mod projection;
use projection::project;
#[path = "mcp_history_index.rs"]
mod index;
#[cfg(target_os = "linux")]
pub(crate) use index::fingerprint as history_fingerprint;
#[cfg(target_os = "linux")]
pub(crate) use index::recovery::{validate_archived_history, validate_history_capture};
#[path = "mcp_history_source.rs"]
mod provider;
use provider::{IdentitySnapshot, Snapshot};
#[path = "mcp_history_scan.rs"]
mod scan;
#[path = "mcp_timeline.rs"]
mod timeline;
pub(crate) use timeline::page as personal_timeline;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Source {
    Plex,
    Quven,
    Jellyfin,
}

#[derive(Clone, Copy, Default, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum GenreMode {
    #[default]
    All,
    Any,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Args {
    source: Source,
    #[serde(default)]
    page: u64,
    query: Option<String>,
    kind: Option<String>,
    #[serde(default = "default_pages")]
    pages: u64,
    after: Option<String>,
    before: Option<String>,
    genre: Option<String>,
    #[serde(default)]
    genres: Vec<String>,
    #[serde(default, rename = "genreMode")]
    genre_mode: GenreMode,
    #[serde(default)]
    pub(super) enrich: bool,
    #[serde(skip)]
    pub(super) libraries: bool,
    #[serde(skip)]
    memory: bool,
    #[serde(default)]
    indexed: bool,
    #[serde(default)]
    resume: bool,
    #[serde(default)]
    group: bool,
    #[serde(default)]
    combined: bool,
    pub(super) series_id: Option<u64>,
    #[serde(default)]
    pub(super) recommend: bool,
}

impl Args {
    /// Derives optional access from the authenticated key, never the request body.
    pub(super) fn permissions(&mut self, scopes: &GrantedScopes) {
        self.libraries = tool_allowed(scopes, "vision_search_media");
        self.memory = tool_allowed(scopes, "vision_memory");
    }

    fn use_catalogue(&self) -> bool {
        let filtered = self.genre.is_some() || !self.genres.is_empty();
        self.group || (!self.combined && (self.enrich || filtered))
    }
}

const MAX_PAGE: u64 = 200_000;

fn default_pages() -> u64 {
    1
}

pub(super) fn parse(value: Value) -> Option<Args> {
    let args: Args = serde_json::from_value(value).ok()?;
    let valid_query = args.query.as_ref().is_none_or(|query| {
        !query.trim().is_empty() && query.len() <= 180 && !query.chars().any(char::is_control)
    });
    let valid_genre = args.genre.as_ref().is_none_or(|value| {
        !value.trim().is_empty() && value.len() <= 80 && !value.chars().any(char::is_control)
    });
    let valid_kind = args
        .kind
        .as_deref()
        .is_none_or(|kind| matches!(kind, "movie" | "episode"));
    let dates_valid = [args.after.as_deref(), args.before.as_deref()]
        .into_iter()
        .flatten()
        .all(valid_day);
    let range_valid = match (&args.after, &args.before) {
        (Some(start), Some(end)) => start <= end,
        _ => true,
    };
    (args.page <= MAX_PAGE
        && (1..=4).contains(&args.pages)
        && (args.pages == 1 || (!args.recommend && args.series_id.is_none()))
        && (!args.combined || args.group || (args.indexed && !args.resume && !args.enrich))
        && args.series_id.is_none_or(|id| id > 0 && args.group)
        && (!args.recommend || (args.group && args.series_id.is_none()))
        && valid_query
        && valid_kind
        && valid_genre
        && args.genres.len() <= 8
        && args.genres.iter().all(|genre| {
            !genre.trim().is_empty() && genre.len() <= 80 && !genre.chars().any(char::is_control)
        })
        && dates_valid
        && range_valid)
        .then_some(args)
}

fn valid_day(value: &str) -> bool {
    let bytes = value.as_bytes();
    let (year, month, day) = (
        value.get(..4).and_then(|v| v.parse::<u32>().ok()),
        value.get(5..7).and_then(|v| v.parse::<u32>().ok()),
        value.get(8..10).and_then(|v| v.parse::<u32>().ok()),
    );
    let calendar_valid = match (year, month, day) {
        (Some(y), Some(m @ 1..=12), Some(d)) => {
            let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
            let max_day = match m {
                2 if leap => 29,
                2 => 28,
                4 | 6 | 9 | 11 => 30,
                _ => 31,
            };
            y >= 1 && (1..=max_day).contains(&d)
        }
        _ => false,
    };
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, ch)| index == 4 || index == 7 || ch.is_ascii_digit())
        && calendar_valid
}

#[test]
fn raw_timeline_is_local_even_with_library_access() {
    let mut input = json!({"source":"plex","combined":true,"genre":"Crime"});
    assert!(parse(input.clone()).is_none());
    input["indexed"] = json!(true);
    let mut args = parse(input.clone()).unwrap();
    args.libraries = true;
    assert!(!args.use_catalogue());
    for name in ["resume", "enrich", "recommend"] {
        let mut invalid = input.clone();
        invalid[name] = json!(true);
        assert!(parse(invalid).is_none());
    }
    input["group"] = json!(true);
    assert!(parse(input).unwrap().use_catalogue());
}

#[test]
fn bilingual_genres_require_each_requested_category_in_all_mode() {
    let item = json!({"kind":"movie","catalogue":{"genres":["Policier","Documentaires"]}});
    let input = json!({"source":"plex","genres":["Crime","Documentary"],"genreMode":"all"});
    let mut args = parse(input).unwrap();
    assert!(history_match(&item, &args));
    args.genres.push("Drama".into());
    assert!(!history_match(&item, &args));
    args.genre_mode = GenreMode::Any;
    assert!(history_match(&item, &args));
    assert!(!history_match(&json!({"kind":"movie"}), &args));
}

/// Normalizes provider genre labels for history filters and recommendations.
pub(crate) fn genre_key(value: &str) -> String {
    let key = media_search::title_words(value);
    match key.as_str() {
        "documentary" | "documentaire" | "documental" | "documentario" | "dokumentarfilm" => {
            "documentary".into()
        }
        "documentaires" | "documentaries" => "documentary".into(),
        "crime" | "policier" | "policiers" | "krimi" | "crimen" | "crimine" => "crime".into(),
        "adventure" | "aventure" => "adventure".into(),
        "comedy" | "comedie" | "comédie" => "comedy".into(),
        "drama" | "drame" => "drama".into(),
        "family" | "familial" | "famille" => "family".into(),
        "fantasy" | "fantastique" => "fantasy".into(),
        "history" | "histoire" | "historique" => "history".into(),
        "horror" | "horreur" => "horror".into(),
        "music" | "musique" => "music".into(),
        "mystery" | "mystere" | "mystère" => "mystery".into(),
        "science fiction" | "sci fi" => "science fiction".into(),
        "tv movie" | "telefilm" | "téléfilm" => "tv movie".into(),
        "war" | "guerre" => "war".into(),
        "reality" | "tele realite" | "telerealite" | "téléréalité" => "reality".into(),
        "children" | "jeunesse" | "enfants" | "kids" => "children".into(),
        "sport" | "sports" => "sport".into(),
        "action adventure" | "action et aventure" => "action adventure".into(),
        "sci fi fantasy" | "science fiction et fantastique" => "sci fi fantasy".into(),
        "war politics" | "guerre et politique" => "war politics".into(),
        _ => key,
    }
}

fn history_match(item: &Value, args: &Args) -> bool {
    let kind_matches = args.kind.as_deref().is_none_or(|kind| item["kind"] == kind);
    let title_matches = args.query.as_ref().is_none_or(|query| {
        let needle = query.trim().to_lowercase();
        ["title", "seriesTitle"].iter().any(|field| {
            item[*field]
                .as_str()
                .is_some_and(|title| title.to_lowercase().contains(&needle))
        }) || [&item["catalogue"]["title"], &item["plexMetadata"]["title"]]
            .iter()
            .any(|title| {
                title
                    .as_str()
                    .is_some_and(|title| title.to_lowercase().contains(&needle))
            })
    });
    let matches_genre = |genre: &String| {
        let key = genre_key(genre);
        !key.is_empty()
            && item["catalogue"]["genres"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .any(|name| genre_key(name) == key)
    };
    let genre_matches = if args.genre.is_none() && args.genres.is_empty() {
        true
    } else {
        let mut requested = args.genre.iter().chain(&args.genres);
        match args.genre_mode {
            GenreMode::All => requested.all(matches_genre),
            GenreMode::Any => requested.any(matches_genre),
        }
    };
    if args.after.is_none() && args.before.is_none() {
        return kind_matches && title_matches && genre_matches;
    }
    let timestamp = history_utc::event_time(item);
    let timestamp = timestamp.as_deref();
    let after_matches = args.after.as_ref().is_none_or(|after| {
        timestamp.is_some_and(|stamp| stamp.get(..10).is_some_and(|day| day >= after.as_str()))
    });
    let before_matches = args.before.as_ref().is_none_or(|before| {
        timestamp.is_some_and(|stamp| stamp.get(..10).is_some_and(|day| day <= before.as_str()))
    });
    kind_matches && title_matches && genre_matches && after_matches && before_matches
}

#[cfg(test)]
fn filter_page(result: &mut Value, args: &Args) {
    if let Some(items) = result["items"].as_array_mut() {
        items.retain(|item| history_match(item, args));
    }
    result["filterScope"] = json!("sourcePage");
    result["absenceProvesUnwatched"] = json!(false);
}

pub(super) async fn read_history(c: Shared, args: Args) -> Value {
    let Some(profile) = IdentitySnapshot::capture(&c).await else {
        return provider::unavailable("identityUnavailable");
    };
    let result = scan::read(&c, &args, &profile).await;
    if !profile.current(&c) {
        return provider::unavailable("identityChanged");
    }
    result
}

fn configured(
    identity: &crate::gateway::personal_identity::PersonalIdentity,
    source: Source,
) -> bool {
    match source {
        Source::Jellyfin => identity.jellyfin_user().is_some(),
        Source::Plex => identity.configured(true),
        Source::Quven => identity.configured(false),
    }
}

fn source_name(source: Source) -> &'static str {
    match source {
        Source::Plex => "plex",
        Source::Quven => "quven",
        Source::Jellyfin => "jellyfin",
    }
}

fn observation_source(item: &Value, args: &Args) -> &'static str {
    if !args.combined {
        return source_name(args.source);
    }
    match item["source"].as_str() {
        Some("plex") => "plex",
        Some("quven") => "quven",
        Some("jellyfin") => "jellyfin",
        _ => "unknown",
    }
}

fn identity_evidence(matched: bool) -> Value {
    json!({
        "scope":"administratorSelectedPersonalAccount",
        "eventIdentityMatched":matched,
        "otherAccountsIncluded":false,
        "providerAdminRoleVerified":false,
        "selectionMethod":"explicitAdministratorConfiguration"
    })
}

async fn collect_pass(c: &Shared, pages: u64) {
    for source in ["plex", "quven", "jellyfin"] {
        let Some(args) = parse(json!({"source":source,"pages":pages})) else {
            continue;
        };
        let Some(profile) = IdentitySnapshot::capture(c).await else {
            continue;
        };
        let report = scan::read(c, &args, &profile).await;
        if !profile.current(c)
            || source == "quven"
            || report["indexSaved"] != true
            || report["interrupted"] == true
        {
            continue;
        }
        let Some(args) = parse(json!({"source":source,"pages":pages,"resume":true})) else {
            continue;
        };
        if index::resume_due(c, &profile.identity, args.source).await && profile.current(c) {
            scan::read(c, &args, &profile).await;
        }
    }
    index::refresh_plex_metadata(c).await;
}

/// Collects bounded personal pages at the configured interval while the gateway is enabled.
pub(crate) async fn collect(c: Shared) {
    use tokio::time::{sleep, Duration, Instant};
    const POLL: Duration = Duration::from_secs(15);
    let mut last: Option<Instant> = None;
    loop {
        if c.gateway.settings.read().await.enabled {
            match crate::gateway::personal_schedule::load(&c).await {
                Ok(plan) if plan.enabled => {
                    let interval = Duration::from_secs(plan.interval_seconds);
                    if last.is_none_or(|stamp| stamp.elapsed() >= interval) {
                        collect_pass(&c, plan.pages).await;
                        last = Some(Instant::now());
                    }
                }
                Ok(_) => {}
                Err(_) => tracing::warn!("Personal history schedule unavailable"),
            }
        }
        sleep(POLL).await;
    }
}

#[cfg(test)]
#[path = "mcp_history_worker_tests.rs"]
mod worker_tests;

#[cfg(test)]
#[path = "mcp_history_tests.rs"]
mod tests;
