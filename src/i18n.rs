pub(crate) fn catalog(language: &str) -> Option<&'static str> {
    match language {
        "fr" => Some(include_str!("i18n/fr.json")),
        "en" => Some(include_str!("i18n/en.json")),
        "it" => Some(include_str!("i18n/it.json")),
        "de" => Some(include_str!("i18n/de.json")),
        "es" => Some(include_str!("i18n/es.json")),
        _ => None,
    }
}

pub(crate) fn supported(language: &str) -> bool {
    catalog(language).is_some()
}

pub(crate) async fn notification_language(config: &crate::Shared) -> String {
    let file = crate::storage::json_file::JsonFile::<Option<serde_json::Value>>::new(
        config.file.with_file_name("interface-languages.json"),
    );
    let preferences = file
        .load_or_default()
        .await
        .ok()
        .flatten()
        .unwrap_or_default();
    let selected = match preferences["notifications"].as_str() {
        Some("application") => preferences["application"].as_str(),
        other => other,
    };
    selected
        .filter(|language| supported(language))
        .unwrap_or("en")
        .to_owned()
}

pub(crate) fn translate(language: &str, key: &str) -> String {
    let lookup = |language| {
        let values: std::collections::BTreeMap<String, String> =
            serde_json::from_str(catalog(language)?).ok()?;
        values.get(key).cloned()
    };
    lookup(language)
        .or_else(|| lookup("fr"))
        .unwrap_or_else(|| key.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn catalogs_have_matching_nonempty_keys() {
        let parse = |language| {
            serde_json::from_str::<BTreeMap<String, String>>(catalog(language).unwrap()).unwrap()
        };
        let french = parse("fr");
        assert!(!french.is_empty());
        for language in ["fr", "en", "it", "de", "es"] {
            let translated = parse(language);
            assert!(french.keys().eq(translated.keys()));
            assert!(translated.values().all(|value| !value.trim().is_empty()));
        }
        assert!(!supported("../fr"));
    }
}
