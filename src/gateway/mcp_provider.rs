//! Private-credential read-only search of approved TMDb and TheTVDB APIs.
use super::*;
use serde::Deserialize;

const MAX_JSON_BYTES: usize = 512 * 1024;
const MAX_MATCHES: usize = 10;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TvdbArgs {
    query: String,
    language: Option<String>,
    kind: Option<String>,
}

pub(super) fn tvdb_args(value: Value) -> Option<TvdbArgs> {
    let args: TvdbArgs = serde_json::from_value(value).ok()?;
    web::valid_text(&args.query).then_some(())?;
    web::language(args.language.as_deref())?;
    if !matches!(args.kind.as_deref().unwrap_or("series"), "series" | "movie") {
        return None;
    }
    Some(args)
}

pub(super) async fn bounded_json(mut response: reqwest::Response) -> Option<Value> {
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|len| len > MAX_JSON_BYTES as u64)
    {
        return None;
    }
    let mut buffer = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if buffer.len().saturating_add(chunk.len()) > MAX_JSON_BYTES {
            return None;
        }
        buffer.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&buffer).ok()
}

fn limited_text(value: &Value, limit: usize) -> Option<String> {
    value
        .as_str()
        .filter(|text| !text.chars().any(char::is_control))
        .map(|text| text.chars().take(limit).collect::<String>())
}

fn tmdb_projection(value: &Value) -> Value {
    let Some(entries) = value.get("results").and_then(Value::as_array) else {
        return json!({"source":"tmdb","availability":"unavailable","matches":[],"readOnly":true});
    };
    let mut matches: Vec<Value> = entries
        .iter()
        .filter_map(|item| {
            let id = item["id"].as_u64().filter(|id| *id > 0)?;
            let kind = item["media_type"].as_str()?;
            if !matches!(kind, "movie" | "tv") {
                return None;
            }
            let title = item["title"].as_str().or_else(|| item["name"].as_str())?;
            if title.trim().is_empty() || title.chars().any(char::is_control) {
                return None;
            }
            let title = title.chars().take(180).collect::<String>();
            Some(json!({
                "id":id,
                "mediaType":kind,
                "title":title,
                "originalTitle":limited_text(
                    if kind=="tv" {&item["original_name"]} else {&item["original_title"]}, 180),
                "releaseDate":limited_text(
                    if kind=="tv" {&item["first_air_date"]} else {&item["release_date"]}, 16),
                "overview":limited_text(&item["overview"], 350),
                "sourceUrl":format!("https://www.themoviedb.org/{kind}/{id}")
            }))
        })
        .take(MAX_MATCHES + 1)
        .collect();
    let truncated = matches.len() > MAX_MATCHES;
    matches.truncate(MAX_MATCHES);
    json!({"source":"tmdb","availability":"confirmed","matches":matches,
        "hasMore":truncated || value["total_pages"].as_u64().is_some_and(|n| n>1),
        "catalogCoverage":"firstPageOnly","readOnly":true})
}

pub(super) async fn tmdb_search(c: Shared, args: web::SearchArgs) -> Value {
    let Some(token) = c.gateway.web.tmdb_token().await else {
        return json!({"source":"tmdb","availability":"disabled","readOnly":true});
    };
    let host = "api.themoviedb.org";
    let Ok(client) = crate::security::network::safe_catalog_client(host).await else {
        return tmdb_projection(&Value::Null);
    };
    let mut url =
        url::Url::parse("https://api.themoviedb.org/3/search/multi").expect("fixed TMDb API URL");
    let locale = match web::language(args.language.as_deref()).unwrap_or("en") {
        "fr" => "fr-FR",
        "es" => "es-ES",
        "it" => "it-IT",
        "de" => "de-DE",
        _ => "en-US",
    };
    url.query_pairs_mut()
        .append_pair("query", args.query.trim())
        .append_pair("language", locale)
        .append_pair("include_adult", "false")
        .append_pair("page", "1");
    let response = client.get(url).bearer_auth(token).send().await;
    let value = match response {
        Ok(response) => bounded_json(response).await.unwrap_or(Value::Null),
        Err(_) => Value::Null,
    };
    tmdb_projection(&value)
}

#[path = "mcp_tvdb_titles.rs"]
mod titles;

#[cfg(test)]
fn tvdb_projection(value: &Value, kind: &str) -> Value {
    ranked_tvdb(value, kind, "", None)
}

fn ranked_tvdb(value: &Value, kind: &str, query: &str, language: Option<&str>) -> Value {
    let words = media_search::title_words(query);
    let Some(entries) = value.get("data").and_then(Value::as_array) else {
        return json!({"source":"tvdb","availability":"unavailable","matches":[],"readOnly":true});
    };
    let mut matches: Vec<Value> = entries
        .iter()
        .filter_map(|item| {
            let raw_id = item["id"].as_str();
            if raw_id.is_some_and(|id| {
                (kind == "series" && id.starts_with("movie-"))
                    || (kind == "movie" && id.starts_with("series-"))
            }) {
                return None;
            }
            let id = item["tvdb_id"]
                .as_str()
                .and_then(|id| id.parse::<u64>().ok())
                .or_else(|| item["tvdb_id"].as_u64());
            let prefixed = item["id"]
                .as_str()
                .and_then(|id| {
                    id.strip_prefix(if kind == "series" {
                        "series-"
                    } else {
                        "movie-"
                    })
                })
                .and_then(|id| id.parse::<u64>().ok());
            if id
                .zip(prefixed)
                .is_some_and(|(first, second)| first != second)
            {
                return None;
            }
            let id = id.or(prefixed).filter(|id| *id > 0)?;
            let name = item["name"].as_str()?;
            if name.trim().is_empty() || name.chars().any(char::is_control) {
                return None;
            }
            let slug = item["slug"].as_str().filter(|slug| {
                !slug.is_empty()
                    && slug.len() <= 160
                    && slug
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            });
            let (translated, aliases, rank) = titles::evidence(item, name, &words, language);
            let route = if kind == "series" { "series" } else { "movies" };
            let source_url = slug.map(|slug| format!("https://thetvdb.com/{route}/{slug}"));
            Some(json!({
                "id":id,
                "mediaType":kind,"localizedTitle":translated,"aliases":aliases,
                "matchRank":rank,"identityVerified":false,
                "title":limited_text(&Value::String(name.to_owned()), 180),
                "overview":limited_text(&item["overview"], 350),
                "year":limited_text(&item["year"], 8),
                "sourceUrl":source_url
            }))
        })
        .collect();
    matches.sort_by_key(|item| item["matchRank"].as_u64());
    let truncated = matches.len() > MAX_MATCHES;
    matches.truncate(MAX_MATCHES);
    json!({"source":"tvdb","truncated":truncated,"availability":"confirmed","matches":matches,
        "catalogCoverage":"searchResultsOnly","readOnly":true,
        "attribution":"Metadata provided by TheTVDB"})
}

pub(super) async fn tvdb_search(c: Shared, args: TvdbArgs) -> Value {
    let Some(credentials) = c.gateway.web.tvdb_credentials().await else {
        return json!({"source":"tvdb","availability":"disabled","readOnly":true});
    };
    let host = "api4.thetvdb.com";
    let Ok(client) = crate::security::network::safe_catalog_client(host).await else {
        return ranked_tvdb(&Value::Null, "series", "", None);
    };
    let mut login = json!({"apikey":credentials.key});
    if let Some(pin) = credentials.pin {
        login["pin"] = json!(pin);
    }
    let response = client
        .post("https://api4.thetvdb.com/v4/login")
        .json(&login)
        .send()
        .await;
    let Some(login_response) = (match response {
        Ok(response) => bounded_json(response).await,
        Err(_) => None,
    }) else {
        return json!({"source":"tvdb","availability":"unavailable","readOnly":true});
    };
    let Some(token) = login_response["data"]["token"]
        .as_str()
        .filter(|token| !token.is_empty() && token.len() <= 2048)
    else {
        return json!({"source":"tvdb","availability":"unavailable","readOnly":true});
    };
    let kind = args.kind.as_deref().unwrap_or("series");
    let mut url =
        url::Url::parse("https://api4.thetvdb.com/v4/search").expect("fixed TheTVDB search URL");
    url.query_pairs_mut()
        .append_pair("query", args.query.trim())
        .append_pair("type", kind);
    let response = client.get(url).bearer_auth(token).send().await;
    let value = match response {
        Ok(response) => bounded_json(response).await.unwrap_or(Value::Null),
        Err(_) => Value::Null,
    };
    ranked_tvdb(&value, kind, &args.query, args.language.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unknown_arguments_and_invalid_tvdb_type() {
        assert!(tvdb_args(json!({"query":"Planet Earth","kind":"series"})).is_some());
        assert!(tvdb_args(json!({"query":"Planet Earth","kind":"person"})).is_none());
        assert!(tvdb_args(json!({"query":"Planet Earth","apiKey":"secret"})).is_none());
        assert!(tvdb_args(json!({"query":"Planet Earth","language":"xx"})).is_none());
    }

    #[test]
    fn tvdb_projection_retains_unlinked_titles_without_unsafe_urls() {
        let response = json!({"data":[
            {"tvdb_id":"51","name":"Valid without slug"},
            {"tvdb_id":"52","name":"Unsafe slug","slug":"../private"},
            {"tvdb_id":"53","name":"Valid slug","slug":"planet-earth"}]});
        let projected = tvdb_projection(&response, "series");
        let matches = projected["matches"].as_array().unwrap();
        assert_eq!(matches.len(), 3);
        assert!(matches[0]["sourceUrl"].is_null());
        assert!(matches[1]["sourceUrl"].is_null());
        assert_eq!(
            matches[2]["sourceUrl"],
            "https://thetvdb.com/series/planet-earth"
        );
    }

    #[test]
    fn untrusted_descriptions_with_control_characters_are_omitted() {
        let tmdb = json!({"results":[{
            "id":13,"media_type":"movie","title":"Valid",
            "original_title":"Hidden\ntext","overview":"Injected\u{0000}detail",
            "release_date":"2026\n01"
        }]});
        let projected = tmdb_projection(&tmdb);
        let item = &projected["matches"][0];
        assert_eq!(item["title"], "Valid");
        assert!(item["originalTitle"].is_null());
        assert!(item["overview"].is_null());
        assert!(item["releaseDate"].is_null());

        let tvdb = json!({"data":[{
            "tvdb_id":"14","name":"Valid","slug":"valid",
            "overview":"Unsafe\ntext","year":"2026\n"
        }]});
        let projected = tvdb_projection(&tvdb, "series");
        let item = &projected["matches"][0];
        assert_eq!(item["id"], 14);
        assert!(item["overview"].is_null());
        assert!(item["year"].is_null());
    }

    #[test]
    fn tvdb_conflicting_ids_are_rejected_without_guessing_identity() {
        let response = json!({"data":[
            {"id":"series-42","tvdb_id":"43","name":"Conflicting","slug":"wrong"},
            {"id":"series-44","tvdb_id":"44","name":"Consistent","slug":"right"},
            {"id":"series-45","name":"Fallback","slug":"fallback"}
        ]});
        let matches = tvdb_projection(&response, "series")["matches"]
            .as_array()
            .unwrap()
            .clone();
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0]["id"], 44);
        assert_eq!(matches[1]["id"], 45);
    }

    #[test]
    fn tvdb_opposite_media_type_prefix_is_never_relabelled() {
        let data = json!({"data":[
            {"id":"movie-42","tvdb_id":"42","name":"Movie only"},
            {"id":"series-43","tvdb_id":"43","name":"Series only"},
            {"id":"series-44","tvdb_id":"44","name":"Series match"},
            {"id":"movie-45","tvdb_id":"45","name":"Movie match"}
        ]});
        let series = tvdb_projection(&data, "series");
        assert_eq!(series["matches"].as_array().unwrap().len(), 2);
        assert_eq!(series["matches"][0]["id"], 43);
        assert_eq!(series["matches"][1]["id"], 44);
        let movies = tvdb_projection(&data, "movie");
        assert_eq!(movies["matches"].as_array().unwrap().len(), 2);
        assert_eq!(movies["matches"][0]["id"], 42);
        assert_eq!(movies["matches"][1]["id"], 45);
    }

    #[test]
    fn tmdb_has_more_when_first_page_contains_more_than_ten_valid_results() {
        let rows: Vec<Value> = (1..=12)
            .map(|id| json!({"id":id,"media_type":"movie","title":format!("Film {id}")}))
            .collect();
        let data = json!({"results":rows,"total_pages":1});
        let projected = tmdb_projection(&data);
        assert_eq!(projected["matches"].as_array().unwrap().len(), MAX_MATCHES);
        assert_eq!(projected["hasMore"], true);
        let short = tmdb_projection(&json!({"results":[{"id":1,"media_type":"movie",
            "title":"One"},{"id":0,"media_type":"movie","title":"Ignored"}],
            "total_pages":1}));
        assert_eq!(short["matches"].as_array().unwrap().len(), 1);
        assert_eq!(short["hasMore"], false);
    }

    #[test]
    fn projects_only_safe_tmdb_and_tvdb_fields() {
        let tmdb = json!({"results":[{"id":123,"media_type":"movie",
            "title":"Disneynature","overview":"Example","api_key":"SECRET","path":"/private"},
            {"id":5,"media_type":"person","name":"Secret"}],"total_pages":2});
        let projected = tmdb_projection(&tmdb);
        assert_eq!(projected["matches"].as_array().unwrap().len(), 1);
        assert_eq!(projected["matches"][0]["id"], 123);
        assert_eq!(projected["hasMore"], true);
        assert!(!projected.to_string().contains("SECRET"));
        let invalid = json!({"results":[{"id":99,"media_type":"movie",
            "title":"\nInjected"},{"id":100,"media_type":"movie",
            "title":"A".repeat(900)}]});
        let safe = tmdb_projection(&invalid);
        assert_eq!(safe["matches"].as_array().unwrap().len(), 1);
        assert_eq!(
            safe["matches"][0]["title"]
                .as_str()
                .unwrap()
                .chars()
                .count(),
            180
        );
        let tvdb = json!({"data":[{"id":"series-42","tvdb_id":"42",
            "name":"Example","slug":"example","secret":"SECRET"},
            {"id":"series-43","tvdb_id":"43","name":"Bad","slug":"../private"}]});
        let projected = tvdb_projection(&tvdb, "series");
        assert_eq!(projected["matches"].as_array().unwrap().len(), 2);
        assert_eq!(projected["matches"][0]["id"], 42);
        assert_eq!(projected["matches"][1]["id"], 43);
        assert!(projected["matches"][1]["sourceUrl"].is_null());
        assert!(!projected.to_string().contains("SECRET"));
    }
}
