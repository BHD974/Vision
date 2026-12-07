use serde_json::Value;

fn field(out: &mut String, label: &str, value: &str, limit: usize) {
    let value: String = value
        .chars()
        .filter(|ch| !ch.is_control())
        .take(limit)
        .collect();
    if !value.trim().is_empty() {
        out.push_str(&format!("\n{label} : {value}"));
    }
}

fn duration(out: &mut String, raw: &Value) {
    if let Some(runtime) = raw["runtime"].as_u64().filter(|n| *n > 0) {
        field(out, "𝐃𝐮𝐫𝐞́𝐞", &format!("{runtime} min"), 32);
    }
}

fn common(out: &mut String, raw: &Value) {
    if let Some(genres) = raw["genres"].as_array() {
        let genres = genres
            .iter()
            .filter_map(Value::as_str)
            .take(12)
            .collect::<Vec<_>>()
            .join(", ");
        field(out, "𝐆𝐞𝐧𝐫𝐞", &genres, 160);
    }
    if let Some(collection) = raw.pointer("/collection/title").and_then(Value::as_str) {
        field(out, "𝐂𝐨𝐥𝐥𝐞𝐜𝐭𝐢𝐨𝐧", collection, 160);
    }
}

fn summary(out: &mut String, raw: &Value) {
    if let Some(summary) = raw["overview"].as_str() {
        field(out, "𝐒𝐲𝐧𝐨𝐩𝐬𝐢𝐬", summary, 700);
    }
}

pub(super) fn movie(title: &str, raw: &Value) -> String {
    let mut out = "🍿 𝐅𝐢𝐥𝐦 🎞️".to_owned();
    field(&mut out, "𝐓𝐢𝐭𝐫𝐞", title, 256);
    duration(&mut out, raw);
    common(&mut out, raw);
    summary(&mut out, raw);
    out
}

fn season_complete(raw: &Value, season: u64) -> bool {
    if season == 0 {
        return false;
    }
    raw["seasons"].as_array().is_some_and(|seasons| {
        let ended = raw["status"].as_str() == Some("ended");
        let later_season = seasons.iter().any(|entry| {
            entry["seasonNumber"].as_u64().is_some_and(|n| n > season)
                && entry["statistics"]["episodeFileCount"]
                    .as_u64()
                    .is_some_and(|n| n > 0)
        });
        if !ended && !later_season {
            return false;
        }
        seasons.iter().any(|entry| {
            let stats = &entry["statistics"];
            entry["seasonNumber"].as_u64() == Some(season)
                && stats["totalEpisodeCount"].as_u64().is_some_and(|total| {
                    total > 0 && stats["episodeFileCount"].as_u64() == Some(total)
                })
        })
    })
}

pub(super) fn series(title: &str, season: u64, episode: u64, raw: &Value) -> String {
    let mut out = if raw["seriesType"].as_str() == Some("anime") {
        "🍿 𝐀𝐧𝐢𝐦𝐞 📺".to_owned()
    } else {
        "🍿 𝐒𝐞́𝐫𝐢𝐞 𝐓𝐕 📺".to_owned()
    };
    let title = match raw["year"].as_u64().filter(|year| *year > 0) {
        Some(year) => format!("{title} ({year})"),
        None => title.to_owned(),
    };
    field(&mut out, "𝐓𝐢𝐭𝐫𝐞", &title, 256);
    duration(&mut out, raw);
    common(&mut out, raw);
    field(&mut out, "𝐒𝐚𝐢𝐬𝐨𝐧", &season.to_string(), 20);
    field(&mut out, "𝐄́𝐩𝐢𝐬𝐨𝐝𝐞", &format!("{episode:02}"), 160);
    if season_complete(raw, season) {
        out.push_str("\n✓ Saison terminée et complète");
    }
    summary(&mut out, raw);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn completion_requires_all_known_episodes_and_evidence_of_season_end() {
        let mut raw = json!({"status":"ended","seasons":[{"seasonNumber":1,"statistics":{"totalEpisodeCount":10,"episodeFileCount":10}}]});
        assert!(season_complete(&raw, 1));
        assert!(!season_complete(&raw, 0));
        raw["status"] = json!("continuing");
        assert!(!season_complete(&raw, 1));
        raw["seasons"].as_array_mut().unwrap().push(json!({
            "seasonNumber": 2, "statistics": {"episodeFileCount": 1}
        }));
        assert!(season_complete(&raw, 1));
        raw["seasons"][0]["statistics"]["episodeFileCount"] = json!(9);
        assert!(!season_complete(&raw, 1));
    }
}
