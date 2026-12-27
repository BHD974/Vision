//! Bounded, read-only media and season options for delegated request selection.
use super::*;

fn invalid() -> ApiError {
    error(StatusCode::BAD_GATEWAY, "Options média Seerr incomplètes")
}

fn selection_state(intent: &RequestIntent, media: &Value) -> &'static str {
    if !media["mediaInfo"].is_object() {
        return "unknown";
    }
    if verify_availability(intent, media).is_ok() {
        "candidate"
    } else {
        "blocked_or_unknown"
    }
}

fn project(media: &Value, kind: &str, id: u64, is4k: bool) -> Result<Value, ApiError> {
    if media["id"].as_u64() != Some(id) {
        return Err(invalid());
    }
    let field = if kind == "movie" { "title" } else { "name" };
    let title = media[field]
        .as_str()
        .filter(|value| !value.trim().is_empty() && value.len() <= 512)
        .filter(|value| !value.chars().any(char::is_control))
        .ok_or_else(invalid)?;
    let mut intent = RequestIntent {
        media_type: kind.to_owned(),
        media_id: id,
        is4k,
        server_id: None,
        root_folder: None,
        confirmation: None,
        seasons: None,
    };
    let mut result = json!({"tmdbId":id,"mediaType":kind,"title":title,"is4k":is4k,
        "requiresFreshPreparation":true});
    if kind == "movie" {
        result["selectionState"] = json!(selection_state(&intent, media));
        return Ok(result);
    }
    let rows = media["seasons"].as_array().ok_or_else(invalid)?;
    if rows.len() > 101 {
        return Err(invalid());
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut choices = Vec::new();
    for row in rows {
        let number = row["seasonNumber"].as_u64().ok_or_else(invalid)?;
        if number > 9999 || !seen.insert(number) {
            return Err(invalid());
        }
        // Specials are not valid Seerr delegated selections.
        if number == 0 {
            continue;
        }
        intent.seasons = Some(vec![number]);
        choices.push(json!({"seasonNumber":number,
            "episodeCount":row["episodeCount"].as_u64(),
            "selectionState":selection_state(&intent, media)}));
    }
    choices.sort_by_key(|row| row["seasonNumber"].as_u64());
    result["seasons"] = json!(choices);
    Ok(result)
}

/// Reads exact provider identity and season candidates, without submitting any request.
pub(crate) async fn read_media_options(
    client: &ArrClient<'_>,
    kind: &str,
    id: u64,
    is4k: bool,
) -> Result<Value, ApiError> {
    if !matches!(kind, "movie" | "tv") || id == 0 {
        return Err(error(StatusCode::BAD_REQUEST, "Identité Seerr invalide"));
    }
    let path = format!("/api/v1/{kind}/{id}");
    let media: Value = client.get_json(&path, MEDIA_READ_ERRORS).await?;
    project(&media, kind, id, is4k)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn season_options_are_exact_bounded_and_format_specific() {
        let mut media = json!({"id":42,"name":"Example","private":"hidden",
            "seasons":[{"seasonNumber":2,"episodeCount":8},{"seasonNumber":0},
                {"seasonNumber":1,"private":"secret"}],
            "mediaInfo":{"status":4,"status4k":1,"seasons":[
                {"seasonNumber":1,"status":5,"status4k":1},
                {"seasonNumber":2,"status":1,"status4k":1}],"requests":[]}});
        let standard = project(&media, "tv", 42, false).unwrap();
        assert_eq!(standard["seasons"].as_array().unwrap().len(), 2);
        assert_eq!(standard["seasons"][0]["seasonNumber"], 1);
        assert_eq!(
            standard["seasons"][0]["selectionState"],
            "blocked_or_unknown"
        );
        assert_eq!(standard["seasons"][1]["selectionState"], "candidate");
        assert!(!standard.to_string().contains("secret"));
        assert!(!standard.to_string().contains("hidden"));
        let ultra = project(&media, "tv", 42, true).unwrap();
        assert_eq!(ultra["seasons"][0]["selectionState"], "candidate");
        assert!(project(&media, "tv", 43, false).is_err());
        media["mediaInfo"] = Value::Null;
        assert_eq!(
            project(&media, "tv", 42, false).unwrap()["seasons"][0]["selectionState"],
            "unknown"
        );
        media["seasons"] = json!([{"seasonNumber":1},{"seasonNumber":1}]);
        assert!(project(&media, "tv", 42, false).is_err());
    }
}
