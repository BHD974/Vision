use super::*;

fn positive(value: &Value) -> Option<u64> {
    value.as_u64().filter(|n| *n > 0)
}

pub(super) fn project(result: &Value) -> Result<Value, ApiError> {
    let invalid = || error(StatusCode::BAD_GATEWAY, "Historique MCP Quven invalide");
    let data = &result["structuredContent"];
    let rows = data["entries"].as_array().ok_or_else(invalid)?;
    let total = data["total"].as_u64().ok_or_else(invalid)?;
    if rows.len() > 50 || rows.len() as u64 > total {
        return Err(invalid());
    }
    let items: Vec<Value> = rows
        .iter()
        .filter_map(|row| {
            let id = row["id"].as_str()?;
            let title = row["title"].as_str()?;
            let kind = row["kind"].as_str()?;
            let at = row["at"].as_str();
            let series = &row["series"];
            Some(json!({
                "mediaId":id,"title":title,"kind":kind,"endedUtc":at,
                "subtitle":row["subtitle"].as_str(),
                "seriesId":row["seriesId"].as_str(),
                "seriesTitle":row["subtitle"].as_str(),
                "series":{"title":series["title"].as_str(),"tvdbId":positive(&series["tvdbId"]),
                    "tmdbId":positive(&series["tmdbId"])},
                "tmdbId":positive(&row["tmdbId"]),"tvdbId":positive(&row["tvdbId"]),
                "seasonNumber":row["seasonNumber"].as_u64(),
                "episodeNumber":positive(&row["episodeNumber"]),
                "watchedToEnd":row["isWatched"].as_bool(),
                "positionSeconds":row["resumeSeconds"].as_u64(),
                "durationSeconds":row["durationSeconds"].as_u64()
            }))
        })
        .collect();
    let skipped = rows.len() - items.len();
    Ok(json!({"items":items,"totalCount":total,"serverWide":false,
        "invalidEntriesSkipped":skipped,
        "completeHistoryEstablished":false,"identityEvidence":"profileScopedMcpKey"}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_explicit_series_ids_and_ignores_episode_ids_for_series() {
        let data = json!({"structuredContent":{"total":2,"entries":[
            {"id":"a","kind":"episode","title":"One","at":"2026-01-01","tvdbId":10,
                "series":{"title":"Example","tvdbId":42,"private":"secret"},
                "seasonNumber":0,"episodeNumber":3},
            {"id":"b","kind":"episode","title":"Two","at":"2026-01-02","tvdbId":11,
                "series":{"tvdbId":0,"tmdbId":"secret"}}
        ]}});
        let page = project(&data).unwrap();
        assert_eq!(page["items"][0]["series"]["tvdbId"], 42);
        assert_eq!(page["items"][0]["seasonNumber"], 0);
        assert_eq!(page["items"][0]["episodeNumber"], 3);
        assert!(page["items"][1]["series"]["tvdbId"].is_null());
        assert!(!page.to_string().contains("secret"));
    }

    #[test]
    fn missing_dates_are_retained_and_inconsistent_totals_rejected() {
        let data = json!({"structuredContent":{"total":1,"entries":[
            {"id":"example","kind":"movie","title":"Example"}
        ]}});
        let page = project(&data).unwrap();
        assert!(page["items"][0]["endedUtc"].is_null());
        let mut invalid = data;
        invalid["structuredContent"]["total"] = json!(0);
        assert!(project(&invalid).is_err());
    }

    #[test]
    fn projects_profile_history_without_unknown_fields() {
        let result = project(&json!({"structuredContent":{"total":1,"entries":[{
            "id":"example","kind":"episode","title":"Example","at":"2026-01-01",
            "isWatched":true,"seriesId":"series","resumeSeconds":null,"private":"ignored"
        }]}}))
        .unwrap();
        assert_eq!(result["items"][0]["watchedToEnd"], true);
        assert!(result["items"][0].get("private").is_none());
        assert_eq!(result["serverWide"], false);
        assert!(project(&json!({"content":[]})).is_err());
    }
}
