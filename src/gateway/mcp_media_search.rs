//! Targeted, paginated catalog search for the Gateway MCP adapter.
use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SearchArgs {
    pub(super) query: String,
    #[serde(default)]
    pub(super) offset: usize,
    pub(super) year: Option<u64>,
    pub(super) genre: Option<String>,
    pub(super) media_type: Option<MediaType>,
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
            && (!music
                || (self.offset == 0
                    && self.year.is_none()
                    && self.genre.is_none()
                    && self.media_type.is_none()))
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
    let genre = genre.map(|genre| normalize_title(genre.trim()));
    let rank = |item: &Value| {
        if genre.as_ref().is_some_and(|genre| {
            !item["genres"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .any(|value| normalize_title(value) == *genre)
        }) {
            return None;
        }
        if year.is_some_and(|year| item["year"].as_u64() != Some(year)) {
            return None;
        }
        if let Some((prefix, identifier)) = query.split_once(':') {
            let field = match prefix {
                "tmdb" => Some("tmdbId"),
                "tvdb" => Some("tvdbId"),
                "imdb" => Some("imdbId"),
                _ => None,
            };
            if let Some(field) = field {
                let value = &item[field];
                return (value.as_str() == Some(identifier)
                    || value
                        .as_u64()
                        .is_some_and(|id| id > 0 && id.to_string() == identifier))
                .then_some(0);
            }
        }
        ["title", "originalTitle", "sortTitle"]
            .iter()
            .filter_map(|field| item.get(field).and_then(Value::as_str))
            .chain(
                item.get("alternateTitles")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str),
            )
            .filter_map(|title| {
                let title = normalize_title(title);
                if title == query {
                    Some(0)
                } else if title.contains(&query) {
                    Some(1)
                } else {
                    None
                }
            })
            .min()
    };
    let mut found: Vec<_> = items
        .iter()
        .filter_map(|item| rank(item).map(|rank| (rank, item)))
        .collect();
    found.sort_by_key(|(rank, item)| (*rank, item["id"].as_u64().unwrap_or(u64::MAX)));
    let total = found.len();
    let results: Vec<Value> = found
        .into_iter()
        .skip(offset)
        .take(20)
        .map(|(_, item)| {
            json!({"id":item.get("id"),"title":item.get("title"),"year":item.get("year"),
                "tmdbId":item.get("tmdbId"),"tvdbId":item.get("tvdbId"),"imdbId":item.get("imdbId"),
                "hasFile":item.get("hasFile"),"quality":item.get("quality"),
                "videoCodec":item.get("videoCodec"),"edition":item.get("edition"),
                "seasonCount":item.get("seasonCount"),"status":item.get("status")})
        })
        .collect();
    json!({"availability":"confirmed","matches":results,"total":total,"offset":offset,"nextOffset":(offset.saturating_add(results.len()) < total).then_some(offset.saturating_add(results.len())),"hasMore":offset.saturating_add(results.len()) < total})
}

pub(super) async fn search_media(c: Shared, args: SearchArgs) -> Value {
    let query = args.query.trim();
    use std::time::Duration;
    let timeout = Duration::from_secs(12);
    let (movies, series) = tokio::join!(
        async {
            if args.media_type == Some(MediaType::Series) {
                return json!({"availability":"notRequested","matches":[]});
            }
            match tokio::time::timeout(
                timeout,
                crate::radarr_catalog::radarr_movies(State(c.clone())),
            )
            .await
            {
                Ok(Ok(Json(value))) => search_projection(
                    &value,
                    "movies",
                    query,
                    args.offset,
                    args.year,
                    args.genre.as_deref(),
                ),
                _ => json!({"availability":"unavailable","matches":[]}),
            }
        },
        async {
            if args.media_type == Some(MediaType::Movie) {
                return json!({"availability":"notRequested","matches":[]});
            }
            match tokio::time::timeout(
                timeout,
                crate::sonarr_catalog::sonarr_series(State(c.clone())),
            )
            .await
            {
                Ok(Ok(Json(value))) => search_projection(
                    &value,
                    "series",
                    query,
                    args.offset,
                    args.year,
                    args.genre.as_deref(),
                ),
                _ => json!({"availability":"unavailable","matches":[]}),
            }
        },
    );
    json!({"movies":movies,"series":series,"readOnly":true,"limitPerSource":20})
}

#[cfg(test)]
#[test]
fn media_search_matches_aliases_without_exposing_paths() {
    let value = json!({"movies":[{"id":1,"title":"Alien","alternateTitles":["Le huitième passager"],
        "rootFolderPath":"/private","relativePath":"secret.mkv"},{"id":2,"title":"Other"}]});
    let result = search_projection(&value, "movies", "PASSAGER", 0, None, None);
    assert_eq!(result["matches"].as_array().unwrap().len(), 1);
    assert_eq!(result["matches"][0]["id"], 1);
    assert!(!result.to_string().contains("/private"));
    assert!(!result.to_string().contains("secret.mkv"));
}

#[cfg(test)]
#[test]
fn media_search_finds_title_beyond_library_sample() {
    let mut movies: Vec<Value> = (1..=6668)
        .map(|id| json!({"id":id,"title":format!("Other {id}")}))
        .collect();
    movies.push(json!({"id":6669,"title":"Example Horizon"}));
    let result = search_projection(
        &json!({"movies":movies}),
        "movies",
        "example horizon",
        0,
        None,
        None,
    );
    assert_eq!(result["total"], 1);
    assert_eq!(result["matches"][0]["id"], 6669);
    assert_eq!(result["hasMore"], false);
}

#[cfg(test)]
#[test]
fn media_search_prioritizes_exact_matches_and_filters_year() {
    let value = json!({"movies":[{"id":1,"title":"Alien 3","year":1992},
        {"id":2,"title":"Alien","year":1979,"tmdbId":348}]});
    let result = search_projection(&value, "movies", "alien", 0, None, None);
    assert_eq!(result["matches"][0]["id"], 2);
    assert_eq!(result["matches"][0]["tmdbId"], 348);
    let result = search_projection(&value, "movies", "alien", 0, Some(1992), None);
    assert_eq!(result["total"], 1);
    assert_eq!(result["matches"][0]["id"], 1);
    let result = search_projection(&value, "movies", "alien", 1, None, None);
    assert_eq!(result["matches"][0]["id"], 1);
    assert_eq!(result["hasMore"], false);
}

#[cfg(test)]
#[test]
fn media_search_normalizes_accents_and_matches_external_ids() {
    let value = json!({"movies":[{"id":1,"title":"Le Géant de fer","tmdbId":10386,
        "imdbId":"tt0129167"},{"id":2,"title":"Other"}]});
    for query in ["GEANT", "ge\u{0301}ant", "tmdb:10386", "imdb:tt0129167"] {
        let result = search_projection(&value, "movies", query, 0, None, None);
        assert_eq!(result["total"], 1);
        assert_eq!(result["matches"][0]["id"], 1);
    }
    assert_eq!(
        search_projection(&value, "movies", "tmdb:103", 0, None, None)["total"],
        0
    );
}

#[cfg(test)]
#[test]
fn media_search_combines_genre_and_year() {
    let value = json!({"movies":[{"id":1,"title":"Alien","year":1979,"genres":["Horror"]},
        {"id":2,"title":"Alien","year":1979,"genres":["Comedy"]}]});
    let result = search_projection(&value, "movies", "alien", 0, Some(1979), Some("horror"));
    assert_eq!(result["total"], 1);
    assert_eq!(result["matches"][0]["id"], 1);
}
