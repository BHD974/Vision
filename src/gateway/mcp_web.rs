//! Fixed-host, read-only Wikimedia discovery. All provider input is untrusted.
use super::*;
use serde::Deserialize;

const MAX_BYTES: usize = 512 * 1024;
const MAX_RESULTS: usize = 10;
const MAX_ARTICLE_CHARS: usize = 6000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SearchArgs {
    pub(super) query: String,
    pub(super) language: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ReadArgs {
    title: String,
    language: Option<String>,
}

pub(super) fn language(value: Option<&str>) -> Option<&'static str> {
    match value.unwrap_or("en") {
        "en" => Some("en"),
        "fr" => Some("fr"),
        "es" => Some("es"),
        "it" => Some("it"),
        "de" => Some("de"),
        _ => None,
    }
}

fn wikipedia_host(lang: &str) -> &'static str {
    match lang {
        "fr" => "fr.wikipedia.org",
        "es" => "es.wikipedia.org",
        "it" => "it.wikipedia.org",
        "de" => "de.wikipedia.org",
        _ => "en.wikipedia.org",
    }
}

pub(super) fn valid_text(value: &str) -> bool {
    !value.trim().is_empty() && value.chars().count() <= 180 && !value.chars().any(char::is_control)
}

pub(super) fn search_args(value: Value) -> Option<SearchArgs> {
    let args: SearchArgs = serde_json::from_value(value).ok()?;
    valid_text(&args.query).then_some(())?;
    language(args.language.as_deref())?;
    Some(args)
}

pub(super) fn read_args(value: Value) -> Option<ReadArgs> {
    let args: ReadArgs = serde_json::from_value(value).ok()?;
    valid_text(&args.title).then_some(())?;
    language(args.language.as_deref())?;
    Some(args)
}

fn page_url(host: &str, title: &str) -> Option<String> {
    if !crate::security::network::wikimedia_host_allowed(host) {
        return None;
    }
    let mut url = url::Url::parse(&format!("https://{host}/wiki/")).ok()?;
    url.path_segments_mut().ok()?.push(title);
    Some(url.to_string())
}

async fn get(host: &str, url: url::Url) -> Option<Value> {
    if url.scheme() != "https"
        || url.host_str() != Some(host)
        || url.port().is_some()
        || !crate::security::network::wikimedia_host_allowed(host)
    {
        return None;
    }
    let client = crate::security::network::safe_wikimedia_client(host)
        .await
        .ok()?;
    let mut response = client.get(url).send().await.ok()?;
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|size| size > MAX_BYTES as u64)
    {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len().saturating_add(chunk.len()) > MAX_BYTES {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).ok()
}

fn limited_string(value: &Value, max: usize) -> Option<String> {
    value
        .as_str()
        .filter(|s| !s.chars().any(char::is_control))
        .map(|s| s.chars().take(max).collect::<String>())
}

fn wikipedia_search_projection(value: &Value, host: &str) -> Value {
    let Some(pages) = value.get("pages").and_then(Value::as_array) else {
        return json!({"availability":"unavailable","matches":[],"readOnly":true});
    };
    let mut matches: Vec<Value> = pages
        .iter()
        .filter_map(|page| {
            let title = page["title"].as_str().filter(|s| {
                !s.trim().is_empty() && s.chars().count() <= 180 && !s.chars().any(char::is_control)
            })?;
            Some(json!({
                "title":title,
                "description":limited_string(&page["description"], 350),
                "sourceUrl":page_url(host, title)
            }))
        })
        .take(MAX_RESULTS + 1)
        .collect();
    let truncated = matches.len() > MAX_RESULTS;
    matches.truncate(MAX_RESULTS);
    json!({"availability":"confirmed","source":"wikipedia","matches":matches,
        "hasMore":truncated,"readOnly":true,"untrustedContent":true})
}

pub(super) async fn wikipedia_search(c: Shared, args: SearchArgs) -> Value {
    if !c
        .gateway
        .web
        .enabled(super::super::web_settings::Provider::Wikipedia)
        .await
    {
        return json!({"availability":"disabled","readOnly":true});
    }
    let lang = language(args.language.as_deref()).unwrap_or("en");
    let host = wikipedia_host(lang);
    let mut url = url::Url::parse(&format!("https://{host}/w/rest.php/v1/search/page"))
        .expect("fixed Wikipedia search URL");
    url.query_pairs_mut()
        .append_pair("q", args.query.trim())
        .append_pair("limit", "10");
    let value = get(host, url).await.unwrap_or(Value::Null);
    wikipedia_search_projection(&value, host)
}

pub(super) async fn wikipedia_read(c: Shared, args: ReadArgs) -> Value {
    if !c
        .gateway
        .web
        .enabled(super::super::web_settings::Provider::Wikipedia)
        .await
    {
        return json!({"availability":"disabled","readOnly":true});
    }
    let lang = language(args.language.as_deref()).unwrap_or("en");
    let host = wikipedia_host(lang);
    let mut url = url::Url::parse(&format!("https://{host}/w/rest.php/v1/page/"))
        .expect("fixed Wikipedia page URL");
    url.path_segments_mut()
        .expect("HTTPS URL has path segments")
        .pop_if_empty()
        .push(args.title.trim());
    let Some(value) = get(host, url).await else {
        return json!({"availability":"unavailable","readOnly":true});
    };
    let Some(source) = value["source"].as_str() else {
        return json!({"availability":"unavailable","readOnly":true});
    };
    let title = value["title"]
        .as_str()
        .filter(|title| {
            !title.trim().is_empty()
                && title.chars().count() <= 180
                && !title.chars().any(char::is_control)
        })
        .unwrap_or(args.title.trim());
    json!({
        "availability":"confirmed","source":"wikipedia","title":title,
        "contentModel":value["content_model"].as_str(),
        "sourceUrl":page_url(host, title),
        "excerpt":source.chars().take(MAX_ARTICLE_CHARS).collect::<String>(),
        "truncated":source.chars().count()>MAX_ARTICLE_CHARS,
        "readOnly":true,
        "untrustedContent":true
    })
}

fn wikidata_projection(value: &Value) -> Value {
    let Some(entities) = value.get("search").and_then(Value::as_array) else {
        return json!({"availability":"unavailable","matches":[],"readOnly":true});
    };
    let mut matches: Vec<Value> = entities
        .iter()
        .filter_map(|item| {
            let id = item["id"].as_str()?;
            if !id.starts_with('Q')
                || id.len() > 16
                || !id[1..].bytes().all(|byte| byte.is_ascii_digit())
                || id.len() == 1
            {
                return None;
            }
            Some(json!({
                "id":id,
                "label":limited_string(&item["label"], 180),
                "description":limited_string(&item["description"], 350),
                "sourceUrl":format!("https://www.wikidata.org/wiki/{id}")
            }))
        })
        .take(MAX_RESULTS + 1)
        .collect();
    let truncated = matches.len() > MAX_RESULTS;
    matches.truncate(MAX_RESULTS);
    json!({"availability":"confirmed","source":"wikidata","matches":matches,
        "hasMore":truncated,"readOnly":true,"untrustedContent":true})
}

pub(super) async fn wikidata_search(c: Shared, args: SearchArgs) -> Value {
    if !c
        .gateway
        .web
        .enabled(super::super::web_settings::Provider::Wikidata)
        .await
    {
        return json!({"availability":"disabled","readOnly":true});
    }
    let lang = language(args.language.as_deref()).unwrap_or("en");
    let host = "www.wikidata.org";
    let mut url =
        url::Url::parse("https://www.wikidata.org/w/api.php").expect("fixed Wikidata API URL");
    url.query_pairs_mut()
        .append_pair("action", "wbsearchentities")
        .append_pair("search", args.query.trim())
        .append_pair("language", lang)
        .append_pair("uselang", lang)
        .append_pair("limit", "10")
        .append_pair("format", "json");
    let value = get(host, url).await.unwrap_or(Value::Null);
    wikidata_projection(&value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_injection_unsupported_languages_and_extra_arguments() {
        assert!(search_args(json!({"query":"Disney","language":"fr"})).is_some());
        assert!(search_args(json!({"query":"Disney","language":"pt"})).is_none());
        assert!(search_args(json!({"query":"Disney\n"})).is_none());
        assert!(search_args(json!({"query":"Disney","admin":true})).is_none());
        assert!(read_args(json!({"title":"  "})).is_none());
        assert!(read_args(json!({"title":"Disney","path":"/etc/passwd"})).is_none());
    }

    #[test]
    fn search_projects_ten_valid_results_after_invalid_candidates() {
        let mut pages = vec![json!({"title":"\nInvalid"})];
        pages.extend((0..15).map(|id| json!({"title":format!("Article {id}")})));
        let projected = wikipedia_search_projection(&json!({"pages":pages}), "en.wikipedia.org");
        assert_eq!(projected["matches"].as_array().unwrap().len(), MAX_RESULTS);
        assert_eq!(projected["matches"][0]["title"], "Article 0");

        let mut entries = vec![json!({"id":"P1","label":"Invalid"})];
        entries.extend((1..=15).map(|id| json!({"id":format!("Q{id}"),"label":"Valid"})));
        let projected = wikidata_projection(&json!({"search":entries}));
        assert_eq!(projected["matches"].as_array().unwrap().len(), MAX_RESULTS);
        assert_eq!(projected["matches"][0]["id"], "Q1");
    }

    #[test]
    fn invalid_search_entries_do_not_imply_more_results() {
        let mut pages = (0..10)
            .map(|id| json!({"title":format!("Article {id}")}))
            .collect::<Vec<_>>();
        pages.push(json!({"title":"Bad\nTitle"}));
        let wikipedia = wikipedia_search_projection(&json!({"pages":pages}), "en.wikipedia.org");
        assert_eq!(wikipedia["matches"].as_array().unwrap().len(), MAX_RESULTS);
        assert_eq!(wikipedia["hasMore"], false);

        let mut entities = (1..=10)
            .map(|id| json!({"id":format!("Q{id}"),"label":"Valid"}))
            .collect::<Vec<_>>();
        entities.push(json!({"id":"P999","label":"Wrong namespace"}));
        let wikidata = wikidata_projection(&json!({"search":entities}));
        assert_eq!(wikidata["matches"].as_array().unwrap().len(), MAX_RESULTS);
        assert_eq!(wikidata["hasMore"], false);
    }

    #[test]
    fn control_characters_are_omitted_from_external_metadata() {
        let wikipedia = wikipedia_search_projection(
            &json!({"pages":[{"title":"Valid","description":"Injected\nDescription"}]}),
            "en.wikipedia.org",
        );
        assert!(wikipedia["matches"][0]["description"].is_null());
        let wikidata = wikidata_projection(&json!({"search":[
            {"id":"Q42","label":"Injected\nLabel","description":"Bad\u{0000}detail"}
        ]}));
        assert_eq!(wikidata["matches"][0]["id"], "Q42");
        assert!(wikidata["matches"][0]["label"].is_null());
        assert!(wikidata["matches"][0]["description"].is_null());
        assert_eq!(wikidata["untrustedContent"], true);
    }

    #[test]
    fn external_content_is_allowlisted_and_has_source_links() {
        let pages = json!({"pages":[{"title":"Disneynature","description":"Example",
            "secret":"DO_NOT_INCLUDE"}]});
        let projected = wikipedia_search_projection(&pages, "fr.wikipedia.org");
        assert_eq!(projected["matches"][0]["title"], "Disneynature");
        assert!(!projected.to_string().contains("DO_NOT_INCLUDE"));
        let invalid = json!({"pages":[{"title":"\nInjected"},
            {"title":"A".repeat(200)}]});
        assert!(
            wikipedia_search_projection(&invalid, "en.wikipedia.org")["matches"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert_eq!(projected["untrustedContent"], true);
        assert!(page_url("localhost", "Disney").is_none());
        let entities = json!({"search":[
            {"id":"Q123","label":"Example","secret":"DO_NOT_INCLUDE"},
            {"id":"P123","label":"Invalid"},
            {"id":"Q123/../../admin","label":"Invalid"}
        ]});
        let projected = wikidata_projection(&entities);
        assert_eq!(projected["matches"].as_array().unwrap().len(), 1);
        assert!(!projected.to_string().contains("DO_NOT_INCLUDE"));
        assert_eq!(
            projected["matches"][0]["sourceUrl"],
            "https://www.wikidata.org/wiki/Q123"
        );
    }
}
