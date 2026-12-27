//! Bounded queue observations for a validated ARR media identity.
use super::*;

const LIMIT: usize = 20;
const WAIT: std::time::Duration = std::time::Duration::from_secs(12);

fn matches_target(row: &Value, args: &Args) -> bool {
    match args.source {
        Source::Radarr => row["movieId"].as_u64() == args.movie_id,
        Source::Sonarr => {
            row["seriesId"].as_u64() == args.series_id
                && row["episodeId"].as_u64() == args.episode_id
        }
    }
}

fn observation(row: &Value) -> Value {
    let size = row["size"].as_f64().filter(|n| *n >= 0.0);
    let remaining = row["sizeleft"].as_f64().filter(|n| *n >= 0.0);
    let bytes = size.zip(remaining).filter(|(total, left)| left <= total);
    let progress = bytes
        .filter(|(total, _)| *total > 0.0)
        .map(|(total, left)| 100.0 * (total - left) / total);
    let status = match row["status"].as_str() {
        Some("downloading" | "paused" | "queued" | "completed" | "failed" | "warning") => {
            row["status"].as_str()
        }
        _ => None,
    };
    json!({"status":status,"sizeBytes":size,"progressPercent":progress,
        "downloadedBytes":bytes.map(|(total, left)| total - left)})
}

fn project(data: &Value, args: &Args) -> Value {
    let source = match args.source {
        Source::Radarr => "radarr",
        Source::Sonarr => "sonarr",
    };
    let snapshot = data
        .as_array()
        .into_iter()
        .flatten()
        .find(|row| row["source"] == source);
    let availability = snapshot
        .and_then(|row| row["availability"].as_str())
        .unwrap_or("unavailable");
    let rows = snapshot
        .filter(|_| matches!(availability, "ok" | "partial"))
        .and_then(|row| row["items"].as_array());
    let mut items = Vec::new();
    let mut count = 0;
    for row in rows
        .into_iter()
        .flatten()
        .filter(|r| matches_target(r, args))
    {
        count += 1;
        if items.len() < LIMIT {
            items.push(observation(row));
        }
    }
    let complete = availability == "ok" && rows.is_some();
    let observed = (complete || count > 0).then_some(count > 0);
    json!({"source":source,"availability":availability,"queueComplete":complete,
        "movieId":args.movie_id,"seriesId":args.series_id,"episodeId":args.episode_id,
        "mediaObserved":observed,"observedMatches":rows.map(|_| count),
        "items":items,"truncated":count > LIMIT,"readOnly":true,
        "exactReleaseVerified":false,"importVerified":false})
}

/// Reads the same sanitized queue snapshots used by the download center.
pub(super) async fn read(c: Shared, args: Args) -> Value {
    let result = tokio::time::timeout(WAIT, crate::downloads::queues(State(c))).await;
    let data = result.map(|Json(rows)| json!(rows)).unwrap_or_default();
    project(&data, &args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_episode_requires_both_ids_and_never_exposes_provider_text() {
        let args = parse(json!({"source":"sonarr","seriesId":7,"episodeId":8})).unwrap();
        let data = json!([{"source":"sonarr","availability":"partial","items":[
            {"seriesId":1,"episodeId":8},{"seriesId":7,"episodeId":9},
            {"seriesId":7,"episodeId":8,"status":"private","title":"private",
                "downloadId":"private","size":100,"sizeleft":25}
        ]}]);
        let result = project(&data, &args);
        assert_eq!(result["observedMatches"], 1);
        assert_eq!(result["mediaObserved"], true);
        assert_eq!(result["items"][0]["progressPercent"], 75.0);
        assert_eq!(result["exactReleaseVerified"], false);
        assert!(!result.to_string().contains("private"));
    }

    #[test]
    fn incomplete_absence_is_unknown_and_invalid_sizes_do_not_imply_progress() {
        let args = parse(json!({"source":"radarr","movieId":42})).unwrap();
        let mut data = json!([{"source":"radarr","availability":"partial","items":[]}]);
        assert!(project(&data, &args)["mediaObserved"].is_null());
        assert!(project(&Value::Null, &args)["observedMatches"].is_null());
        data[0]["availability"] = json!("ok");
        assert_eq!(project(&data, &args)["mediaObserved"], false);
        let row = json!({"movieId":42,"size":10,"sizeleft":20});
        data[0]["items"] = json!(vec![row; LIMIT + 1]);
        let result = project(&data, &args);
        assert_eq!(result["truncated"], true);
        assert!(result["items"][0]["progressPercent"].is_null());
    }
}
