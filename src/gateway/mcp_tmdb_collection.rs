//! Fixed-host TMDb movie collection resolution. External responses are untrusted.
use super::*;

const MAX_COLLECTION_MOVIES: usize = 100;

fn project(value: &Value, id: u64) -> Value {
    if value["id"].as_u64() != Some(id) {
        return json!({"availability":"unavailable","items":[],"membershipVerified":false});
    }
    let Some(parts) = value["parts"].as_array() else {
        return json!({"availability":"unavailable","items":[],"membershipVerified":false});
    };
    if parts.is_empty() {
        return json!({"availability":"incomplete","items":[],"membershipVerified":false});
    }
    if parts.len() > MAX_COLLECTION_MOVIES {
        return json!({"availability":"tooLarge","items":[],"membershipVerified":false});
    }
    let mut ids = std::collections::HashSet::new();
    let mut items = Vec::new();
    for part in parts {
        let Some(movie_id) = part["id"].as_u64().filter(|n| *n > 0) else {
            return json!({"availability":"incomplete","items":[],"membershipVerified":false});
        };
        let Some(title) = part["title"].as_str().filter(|s| {
            !s.trim().is_empty() && s.chars().count() <= 180 && !s.chars().any(char::is_control)
        }) else {
            return json!({"availability":"incomplete","items":[],"membershipVerified":false});
        };
        if !ids.insert(movie_id) {
            return json!({"availability":"incomplete","items":[],"membershipVerified":false});
        }
        items.push(json!({"title":title,"tmdbId":movie_id}));
    }
    json!({"availability":"confirmed","collectionId":id,
        "collectionName":value["name"].as_str().filter(|name| {
            !name.trim().is_empty() && !name.chars().any(char::is_control)
        }).map(|name|name.chars().take(120).collect::<String>()),
        "items":items,"membershipVerified":true,"membershipSource":"tmdbCollectionDetails",
        "membershipScope":"tmdbPartsAtRequestTime","canonicalEverComplete":false,
        "sourceUrl":format!("https://www.themoviedb.org/collection/{id}"),"readOnly":true})
}

pub(super) async fn resolve(c: &Shared, id: u64, language: Option<&str>) -> Value {
    if id == 0 || web::language(language).is_none() {
        return json!({"availability":"invalid","items":[],"membershipVerified":false});
    }
    let Some(token) = c.gateway.web.tmdb_token().await else {
        return json!({"availability":"disabled","items":[],"membershipVerified":false});
    };
    let Ok(client) = crate::security::network::safe_catalog_client("api.themoviedb.org").await
    else {
        return json!({"availability":"unavailable","items":[],"membershipVerified":false});
    };
    let mut url = url::Url::parse(&format!("https://api.themoviedb.org/3/collection/{id}"))
        .expect("fixed TMDb host and numeric collection ID");
    let locale = match web::language(language).unwrap_or("en") {
        "fr" => "fr-FR",
        "es" => "es-ES",
        "it" => "it-IT",
        "de" => "de-DE",
        _ => "en-US",
    };
    url.query_pairs_mut().append_pair("language", locale);
    let response = client.get(url).bearer_auth(token).send().await;
    let value = match response {
        Ok(response) => providers::bounded_json(response)
            .await
            .unwrap_or(Value::Null),
        Err(_) => Value::Null,
    };
    project(&value, id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collection_name_cannot_include_control_characters() {
        let collection = json!({"id":88,"name":"Bad\nLabel","parts":[{"id":348,"title":"Alien"}]});
        let projected = project(&collection, 88);
        assert!(projected["collectionName"].is_null());
        assert_eq!(projected["items"][0]["tmdbId"], 348);
        assert_eq!(projected["membershipVerified"], true);
    }

    #[test]
    fn membership_must_have_exact_collection_id_and_complete_unique_parts() {
        let data = json!({"id":88,"name":"Alien Collection","parts":[
            {"id":348,"title":"Alien"},{"id":679,"title":"Aliens"}
        ]});
        let result = project(&data, 88);
        assert_eq!(result["membershipVerified"], true);
        assert_eq!(result["items"][0]["tmdbId"], 348);
        assert_eq!(result["canonicalEverComplete"], false);
        assert_eq!(project(&data, 89)["membershipVerified"], false);
        assert_eq!(
            project(&json!({"id":88,"parts":[]}), 88)["availability"],
            "incomplete"
        );
        let invalid =
            json!({"id":88,"parts":[{"id":348,"title":"Alien"},{"id":348,"title":"Duplicate"}]});
        assert_eq!(project(&invalid, 88)["availability"], "incomplete");
        assert_eq!(
            project(&json!({"id":88}), 88)["availability"],
            "unavailable"
        );
    }
}
