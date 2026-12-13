//! Fixed-host, read-only TMDb person search. Search results do not prove identity.
use super::*;

const LIMIT: usize = 10;

fn project(value: &Value) -> Value {
    let Some(rows) = value["results"].as_array() else {
        return json!({"availability":"unavailable","matches":[],"readOnly":true});
    };
    let mut matches: Vec<Value> = rows
        .iter()
        .filter_map(|row| {
            let id = row["id"].as_u64().filter(|id| *id > 0)?;
            let name = row["name"].as_str().filter(|s| {
                !s.trim().is_empty() && s.chars().count() <= 180 && !s.chars().any(char::is_control)
            })?;
            let department = row["known_for_department"]
                .as_str()
                .filter(|s| s.chars().count() <= 60 && !s.chars().any(char::is_control));
            Some(
                json!({"personId":id,"name":name,"knownForDepartment":department,
                "sourceUrl":format!("https://www.themoviedb.org/person/{id}")}),
            )
        })
        .take(LIMIT + 1)
        .collect();
    let truncated = matches.len() > LIMIT;
    matches.truncate(LIMIT);
    json!({"availability":"confirmed","source":"tmdb","matches":matches,
        "hasMore":truncated || value["total_pages"].as_u64().is_some_and(|pages| pages>1),
        "catalogCoverage":"firstPageOnly","identityVerified":false,"readOnly":true})
}

pub(super) async fn search(c: Shared, args: web::SearchArgs) -> Value {
    let Some(token) = c.gateway.web.tmdb_token().await else {
        return json!({"availability":"disabled","readOnly":true});
    };
    let Ok(client) = crate::security::network::safe_catalog_client("api.themoviedb.org").await
    else {
        return project(&Value::Null);
    };
    let mut url = url::Url::parse("https://api.themoviedb.org/3/search/person")
        .expect("fixed TMDb people search URL");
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
    let result = client.get(url).bearer_auth(token).send().await;
    let value = match result {
        Ok(response) => providers::bounded_json(response)
            .await
            .unwrap_or(Value::Null),
        Err(_) => Value::Null,
    };
    project(&value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn person_search_omits_control_characters_from_department_metadata() {
        let projected = project(&json!({"results":[{
            "id":97,"name":"A Director","known_for_department":"Directing\nInjected"
        }]}));
        assert_eq!(projected["matches"][0]["personId"], 97);
        assert!(projected["matches"][0]["knownForDepartment"].is_null());
        assert_eq!(projected["identityVerified"], false);
    }

    #[test]
    fn person_search_detects_extra_valid_results_on_one_page() {
        let rows: Vec<Value> = (1..=12)
            .map(|id| json!({"id":id,"name":format!("Person {id}")}))
            .collect();
        let projected = project(&json!({"results":rows,"total_pages":1}));
        assert_eq!(projected["matches"].as_array().unwrap().len(), LIMIT);
        assert_eq!(projected["hasMore"], true);
        let short = project(&json!({"results":[{"id":1,"name":"Known"},
            {"id":0,"name":"Invalid"}],"total_pages":1}));
        assert_eq!(short["matches"].as_array().unwrap().len(), 1);
        assert_eq!(short["hasMore"], false);
    }

    #[test]
    fn person_search_projects_safe_ids_without_identity_claims() {
        let data = json!({"total_pages":2,"results":[
            {"id":25,"name":"Director A","known_for_department":"Directing",
                "api_key":"SECRET","biography":"PRIVATE"},
            {"id":0,"name":"Bad"}, {"id":26,"name":"\nInvalid"}]});
        let result = project(&data);
        assert_eq!(result["matches"].as_array().unwrap().len(), 1);
        assert_eq!(result["matches"][0]["personId"], 25);
        assert_eq!(result["identityVerified"], false);
        assert_eq!(result["hasMore"], true);
        assert!(!result.to_string().contains("SECRET"));
        assert!(!result.to_string().contains("PRIVATE"));
    }
}
