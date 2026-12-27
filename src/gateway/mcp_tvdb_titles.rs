//! Bounded title evidence for TVDB results. Never infer identity from a title.
use super::*;

fn safe_title(value: &Value) -> Option<String> {
    let title = limited_text(value, 180)?;
    (!title.trim().is_empty()).then_some(title)
}

pub(super) fn evidence(
    item: &Value,
    name: &str,
    words: &str,
    language: Option<&str>,
) -> (Option<String>, Vec<String>, u8) {
    let translations = &item["translations"];
    let translated = language.and_then(|code| {
        let key = match code {
            "fr" => "fra",
            "es" => "spa",
            "de" => "deu",
            "it" => "ita",
            "en" => "eng",
            _ => return None,
        };
        safe_title(&translations[key]).or_else(|| safe_title(&translations[code]))
    });
    let aliases: Vec<_> = item["aliases"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(safe_title)
        .take(8)
        .collect();
    let exact = |text: &str| !words.is_empty() && media_search::title_words(text) == words;
    let rank = if exact(name) || translated.as_deref().is_some_and(exact) {
        0
    } else if aliases.iter().any(|alias| exact(alias)) {
        1
    } else {
        2
    };
    (translated, aliases, rank)
}

#[cfg(test)]
#[test]
fn translation_and_alias_ranking_precede_the_result_limit() {
    let mut rows: Vec<_> = (1..=12)
        .map(|id| json!({"tvdb_id":id,"name":"Other"}))
        .collect();
    rows.push(json!({"tvdb_id":13,"name":"A","aliases":["Les Îles","bad\nvalue"]}));
    rows.push(json!({"tvdb_id":14,"name":"B","translations":{"fra":"Les Îles"}}));
    let data = json!({"data":rows});
    let result = ranked_tvdb(&data, "series", "les iles", Some("fr"));
    let items = &result["matches"];
    assert_eq!(items[0]["id"], 14);
    assert_eq!(items[1]["id"], 13);
    assert_eq!(items[1]["aliases"], json!(["Les Îles"]));
    assert_eq!(items[0]["identityVerified"], false);
    assert_eq!(result["truncated"], true);
}
