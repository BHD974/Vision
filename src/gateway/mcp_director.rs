//! TMDb director filmography: bounded external credits, with explicit scope limits.
use super::*;

const LIMIT: usize = 100;

fn project(value: &Value, id: u64) -> Value {
    if value["id"].as_u64() != Some(id) {
        return json!({"availability":"unavailable","items":[],"membershipVerified":false});
    }
    let Some(credits) = value["movie_credits"]["crew"].as_array() else {
        return json!({"availability":"unavailable","items":[],"membershipVerified":false});
    };
    let directed: Vec<&Value> = credits
        .iter()
        .filter(|item| item["job"] == "Director")
        .collect();
    if directed.is_empty() {
        return json!({"availability":"incomplete","items":[],"membershipVerified":false});
    }
    if directed.len() > LIMIT {
        return json!({"availability":"tooLarge","items":[],"membershipVerified":false});
    }
    let mut ids = std::collections::HashSet::new();
    let mut items = Vec::new();
    for film in directed {
        let Some(tmdb_id) = film["id"].as_u64().filter(|id| *id > 0) else {
            return json!({"availability":"incomplete","items":[],"membershipVerified":false});
        };
        let Some(title) = film["title"].as_str().filter(|s| {
            !s.trim().is_empty() && s.chars().count() <= 180 && !s.chars().any(char::is_control)
        }) else {
            return json!({"availability":"incomplete","items":[],"membershipVerified":false});
        };
        if !ids.insert(tmdb_id) {
            return json!({"availability":"incomplete","items":[],"membershipVerified":false});
        }
        items.push(json!({"title":title,"tmdbId":tmdb_id}));
    }
    json!({"availability":"confirmed","personId":id,
        "personName":value["name"].as_str().filter(|name| {
            !name.trim().is_empty() && !name.chars().any(char::is_control)
        }).map(|name|name.chars().take(120).collect::<String>()),
        "items":items,"membershipVerified":true,"membershipSource":"tmdbPersonMovieCredits",
        "membershipScope":"creditedDirectorMoviesAtRequestTime",
        "completeLifetimeFilmographyEstablished":false,
        "sourceUrl":format!("https://www.themoviedb.org/person/{id}"),"readOnly":true})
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
    let mut url = url::Url::parse(&format!("https://api.themoviedb.org/3/person/{id}"))
        .expect("fixed TMDb host and numeric person ID");
    let locale = match web::language(language).unwrap_or("en") {
        "fr" => "fr-FR",
        "es" => "es-ES",
        "it" => "it-IT",
        "de" => "de-DE",
        _ => "en-US",
    };
    url.query_pairs_mut()
        .append_pair("language", locale)
        .append_pair("append_to_response", "movie_credits");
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
    fn only_exact_director_movie_ids_count() {
        let credits = json!({"id":525,"name":"Director","movie_credits":{"crew":[
            {"id":5,"title":"Film A","job":"Director"},
            {"id":6,"title":"Film B","job":"Producer"},
            {"id":7,"title":"Film C","job":"Director"}]}});
        let result = project(&credits, 525);
        assert_eq!(result["membershipVerified"], true);
        assert_eq!(result["items"].as_array().unwrap().len(), 2);
        assert_eq!(result["completeLifetimeFilmographyEstablished"], false);
        assert_eq!(project(&credits, 123)["membershipVerified"], false);
        assert_eq!(
            project(&json!({"id":525,"movie_credits":{"crew":[]}}), 525)["availability"],
            "incomplete"
        );
    }
    #[test]
    fn person_name_cannot_include_control_characters() {
        let credits = json!({"id":525,"name":"Bad\nLabel","movie_credits":{"crew":[
            {"id":5,"title":"Film A","job":"Director"}]}});
        let projected = project(&credits, 525);
        assert!(projected["personName"].is_null());
        assert_eq!(projected["items"][0]["tmdbId"], 5);
        assert_eq!(projected["membershipVerified"], true);
    }

    #[test]
    fn invalid_or_duplicate_director_credits_are_never_verified() {
        let duplicates = json!({"id":5,"movie_credits":{"crew":[
            {"id":9,"title":"Film","job":"Director"},
            {"id":9,"title":"Film","job":"Director"}]}});
        assert_eq!(project(&duplicates, 5)["availability"], "incomplete");
        assert_eq!(project(&json!({"id":5}), 5)["availability"], "unavailable");
    }
}
