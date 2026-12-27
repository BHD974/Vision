//! Targeted, paginated catalog search for the Gateway MCP adapter.
use super::*;

#[path = "mcp_media_fallback.rs"]
mod fallback;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SearchArgs {
    pub(super) query: String,
    #[serde(default)]
    pub(super) offset: usize,
    pub(super) year: Option<u64>,
    pub(super) genre: Option<String>,
    pub(super) media_type: Option<MediaType>,
    #[serde(default)]
    pub(super) include_details: bool,
    pub(super) season: Option<u64>,
    #[serde(default)]
    pub(super) search_seerr: bool,
    pub(super) seerr_page: Option<u32>,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum MediaType {
    Movie,
    Series,
}

impl SearchArgs {
    pub(super) fn valid(&self, music: bool) -> bool {
        let query = self.query.trim();
        !query.is_empty()
            && query.chars().count() <= 180
            && !query.chars().any(char::is_control)
            && self.offset <= 100_000
            && self.year.is_none_or(|year| (1800..=2200).contains(&year))
            && self.genre.as_ref().is_none_or(|genre| {
                !genre.trim().is_empty()
                    && genre.chars().count() <= 80
                    && !genre.chars().any(char::is_control)
            })
            && (!self.include_details || (!music && self.media_type.is_some() && self.offset == 0))
            && (self.season.is_none()
                || (self.include_details && self.media_type == Some(MediaType::Series)))
            && (!self.search_seerr || (!music && self.media_type.is_some() && self.offset == 0))
            && self.seerr_page.is_none_or(|page| {
                self.search_seerr && (1..=crate::seerr::MAX_PAGE).contains(&page)
            })
            && (!music
                || (self.year.is_none() && self.genre.is_none() && self.media_type.is_none()))
    }
}

fn normalize_title(value: &str) -> String {
    let mut result = String::new();
    for ch in value.chars().flat_map(char::to_lowercase) {
        match ch {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => result.push('a'),
            'è' | 'é' | 'ê' | 'ë' => result.push('e'),
            'ì' | 'í' | 'î' | 'ï' => result.push('i'),
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => result.push('o'),
            'ù' | 'ú' | 'û' | 'ü' => result.push('u'),
            'ý' | 'ÿ' => result.push('y'),
            'ç' => result.push('c'),
            'ñ' => result.push('n'),
            'œ' => result.push_str("oe"),
            'æ' => result.push_str("ae"),
            'ß' => result.push_str("ss"),
            '\u{0300}'..='\u{036f}' => {}
            _ => result.push(ch),
        }
    }
    result
}

pub(super) fn title_words(value: &str) -> String {
    normalized_words(&normalize_title(value))
}

fn normalized_words(value: &str) -> String {
    value
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn external_query(query: &str) -> Option<(&'static str, &str)> {
    let (prefix, identifier) = query.split_once(':')?;
    let field = match prefix {
        "tmdb" => "tmdbId",
        "tvdb" => "tvdbId",
        "imdb" => "imdbId",
        _ => return None,
    };
    Some((field, identifier))
}

fn search_projection(
    value: &Value,
    key: &str,
    query: &str,
    offset: usize,
    year: Option<u64>,
    genre: Option<&str>,
) -> Value {
    let Some(items) = value.get(key).and_then(Value::as_array) else {
        return json!({"availability":"unavailable","matches":[]});
    };
    let query = normalize_title(query);
    if query.trim().is_empty() {
        return json!({"availability":"confirmed","matches":[],"total":0,"hasMore":false});
    }
    let external = external_query(&query);
    let words = normalized_words(&query);
    let subtitle = query.split_once(':').and_then(|(prefix, suffix)| {
        let words = title_words(suffix);
        (!prefix.trim().is_empty() && words.split_whitespace().count() >= 2).then_some(words)
    });
    let genre = genre.map(history::genre_key);
    let rank = |item: &Value| {
        if genre.as_ref().is_some_and(|genre| {
            !item["genres"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .any(|value| history::genre_key(value) == *genre)
        }) {
            return None;
        }
        if year.is_some_and(|year| item["year"].as_u64() != Some(year)) {
            return None;
        }
        if let Some((field, identifier)) = external {
            let identifier = identifier.trim();
            if identifier.is_empty() {
                return None;
            }
            let value = &item[field];
            return (value.as_str() == Some(identifier)
                || value
                    .as_u64()
                    .is_some_and(|id| id > 0 && id.to_string() == identifier))
            .then_some(0);
        }
        ["title", "originalTitle", "sortTitle"]
            .iter()
            .filter_map(|field| item.get(field).and_then(Value::as_str))
            .chain(
                item.get("alternateTitles")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|alias| alias.as_str().or_else(|| alias["title"].as_str())),
            )
            .filter_map(|title| {
                let title = normalize_title(title);
                if title == query {
                    return Some(0);
                }
                let candidate = normalized_words(&title);
                if !words.is_empty() && candidate == words {
                    Some(1)
                } else if title.contains(&query) {
                    Some(2)
                } else if !words.is_empty() && candidate.contains(&words) {
                    Some(3)
                } else if subtitle.as_ref().is_some_and(|s| *s == candidate) {
                    Some(4)
                } else {
                    None
                }
            })
            .min()
    };
    let mut found: Vec<_> = items
        .iter()
        .enumerate()
        .filter_map(|(pos, item)| {
            let id = item["id"].as_u64().unwrap_or(u64::MAX);
            Some((rank(item)?, id, pos))
        })
        .collect();
    let total = found.len();
    let hints_only = total > 0 && found.iter().all(|entry| entry.0 == 4);
    // The original position breaks ties deterministically across page boundaries.
    let start = offset.min(total);
    let end = start.saturating_add(20).min(total);
    if end < total {
        found.select_nth_unstable(end);
    }
    if start > 0 && start < end {
        found[..end].select_nth_unstable(start);
    }
    found[start..end].sort_unstable();
    let results: Vec<Value> = found[start..end]
        .iter()
        .map(|&(rank, _, pos)| {
            let item = &items[pos];
            json!({"id":item.get("id"),"title":item.get("title"),"year":item.get("year"),
                "tmdbId":item.get("tmdbId"),"tvdbId":item.get("tvdbId"),"imdbId":item.get("imdbId"),
                "matchRank":rank,"subtitleHint":rank==4,"hasFile":item.get("hasFile"),"quality":item.get("quality"),
                "videoCodec":item.get("videoCodec"),"edition":item.get("edition"),
                "seasonCount":item.get("seasonCount"),"status":item.get("status"),
                "monitored":item["monitored"].as_bool(),"isAvailable":item["isAvailable"].as_bool(),
                "qualityProfileId":item["qualityProfileId"].as_u64(),
                "minimumAvailability":item.get("minimumAvailability"),"seriesType":item.get("seriesType")})
        })
        .collect();
    let next = offset.saturating_add(results.len());
    json!({"availability":"confirmed","matches":results,"total":total,"offset":offset,
        "snapshotStable":false,"genreMetadataRequired":genre.is_some(),
        "nextOffset":(next < total).then_some(next),"hasMore":next < total,
        "requiresDisambiguation":total > 1 || hints_only,"subtitleHintsOnly":hints_only})
}

fn details_reason(result: &Value) -> &'static str {
    if result["availability"] != "confirmed" {
        "catalogUnavailable"
    } else {
        match result["total"].as_u64() {
            Some(0) => "noMatch",
            Some(1) if result["subtitleHintsOnly"] == true => "unverifiedSubtitle",
            Some(1) => "detailsUnavailable",
            Some(_) => "ambiguousMatch",
            None => "catalogUnavailable",
        }
    }
}

#[cfg(test)]
#[test]
fn consolidated_details_explain_missing_results() {
    for (total, reason) in [
        (0, "noMatch"),
        (1, "detailsUnavailable"),
        (2, "ambiguousMatch"),
    ] {
        assert_eq!(
            details_reason(&json!({"availability":"confirmed","total":total})),
            reason
        );
    }
    assert_eq!(
        details_reason(&json!({"availability":"unavailable"})),
        "catalogUnavailable"
    );
}

fn unique_media_id(result: &Value) -> Option<u64> {
    if result["availability"] != "confirmed" || result["total"] != 1 {
        return None;
    }
    let first = &result["matches"][0];
    if first["subtitleHint"] == true {
        return None;
    }
    first["id"].as_u64().filter(|id| *id > 0)
}

#[cfg(test)]
#[test]
fn consolidated_details_require_one_confirmed_match() {
    let result = json!({"availability":"confirmed","total":1,"matches":[{"id":7}]});
    assert_eq!(unique_media_id(&result), Some(7));
    let ambiguous = json!({"availability":"confirmed","total":2,"matches":[{"id":7}]});
    assert_eq!(unique_media_id(&ambiguous), None);
    assert_eq!(
        unique_media_id(&json!({"availability":"unavailable"})),
        None
    );
}

pub(super) async fn search_media(c: Shared, args: SearchArgs) -> Value {
    let query = args.query.trim();
    use std::time::Duration;
    let timeout = Duration::from_secs(12);
    let deadline = tokio::time::Instant::now() + timeout;
    let (movies, series) = tokio::join!(
        async {
            if args.media_type == Some(MediaType::Series) {
                return json!({"availability":"notRequested","matches":[]});
            }
            let catalog = crate::radarr_catalog::search_catalog(c.clone(), args.include_details);
            match tokio::time::timeout_at(deadline, catalog).await {
                Ok(Ok(Json(value))) => {
                    let mut result = search_projection(
                        &value,
                        "movies",
                        query,
                        args.offset,
                        args.year,
                        args.genre.as_deref(),
                    );
                    if args.include_details {
                        if let Some(id) = unique_media_id(&result) {
                            let read = super::media::movie_details_from_catalog;
                            let details = read(c.clone(), &value, id);
                            result["details"] = bounded_details(deadline, details).await;
                        } else {
                            result["details"] = Value::Null;
                            result["detailsReason"] = details_reason(&result).into();
                        }
                    }
                    result
                }
                _ => json!({"availability":"unavailable","matches":[]}),
            }
        },
        async {
            if args.media_type == Some(MediaType::Movie) {
                return json!({"availability":"notRequested","matches":[]});
            }
            let catalog = crate::sonarr_catalog::search_catalog(c.clone());
            match tokio::time::timeout_at(deadline, catalog).await {
                Ok(Ok(Json(value))) => {
                    let mut result = search_projection(
                        &value,
                        "series",
                        query,
                        args.offset,
                        args.year,
                        args.genre.as_deref(),
                    );
                    if args.include_details {
                        result["details"] = match unique_media_id(&result) {
                            Some(id) => {
                                let details = super::media::series_details(
                                    c.clone(),
                                    super::media::SeriesArgs {
                                        series_id: id,
                                        season: args.season,
                                        offset: 0,
                                    },
                                );
                                bounded_details(deadline, details).await
                            }
                            None => Value::Null,
                        };
                    }
                    if args.include_details && result["details"].is_null() {
                        result["detailsReason"] = details_reason(&result).into();
                    }
                    result
                }
                _ => json!({"availability":"unavailable","matches":[]}),
            }
        },
    );
    let mut result = json!({"movies":movies,"series":series,"readOnly":true,"limitPerSource":20});
    if args.include_details {
        for source in ["movies", "series"] {
            let item = &mut result[source];
            if item["availability"] == "unavailable" {
                item["detailsReason"] = json!("catalogUnavailable");
            } else if item["details"]["availability"]
                .as_str()
                .is_some_and(|state| state != "confirmed")
            {
                item["detailsReason"] = json!("detailsUnavailable");
            }
        }
    }
    if args.search_seerr {
        let read = fallback::search(c, &args, &result);
        let seerr = bounded_details(deadline, read).await;
        result["seerr"] = seerr;
    }
    result
}

async fn bounded_details(
    deadline: tokio::time::Instant,
    read: impl std::future::Future<Output = Value>,
) -> Value {
    tokio::time::timeout_at(deadline, read)
        .await
        .unwrap_or_else(|_| json!({"availability":"unavailable","reason":"timeout"}))
}

#[cfg(test)]
#[path = "mcp_music_http_tests.rs"]
mod music_http_tests;

#[cfg(test)]
#[path = "mcp_media_search_tests.rs"]
mod tests;
