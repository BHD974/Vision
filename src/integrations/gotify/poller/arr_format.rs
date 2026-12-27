use super::super::arr_classify::{notification_series_type, SeriesType};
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

#[path = "arr_genres.rs"]
mod genres;

pub(super) fn with_year(title: &str, year: Option<u64>) -> String {
    let mut base = title.trim_end();
    let Some(year) = year.filter(|n| *n > 0) else {
        return base.to_owned();
    };
    let suffix = format!("({year})");
    while let Some(shorter) = base.strip_suffix(&suffix) {
        base = shorter.trim_end();
    }
    if base.is_empty() {
        return suffix;
    }
    format!("{base} {suffix}")
}

fn common(out: &mut String, raw: &Value, language: &str) {
    if let Some(genres) = raw["genres"].as_array() {
        let genres = genres
            .iter()
            .filter_map(Value::as_str)
            .take(12)
            .map(|name| genres::localize(name, language))
            .collect::<Vec<_>>()
            .join(", ");
        field(out, "𝐆𝐞𝐧𝐫𝐞", &genres, 160);
    }
    if let Some(collection) = raw.pointer("/collection/title").and_then(Value::as_str) {
        field(out, "𝐂𝐨𝐥𝐥𝐞𝐜𝐭𝐢𝐨𝐧", collection, 160);
    }
}

const SYNOPSIS_LIMIT: usize = 700;

// Keep complete words (including combining marks) and reserve room for the ellipsis.
fn synopsis_text(value: &str, limit: usize) -> String {
    if limit == 0 {
        return String::new();
    }
    let mut words = value
        .split(|ch: char| ch.is_whitespace() || ch.is_control())
        .filter(|word| !word.is_empty())
        .peekable();
    let mut result = String::new();
    let mut remaining = limit;
    while let Some(word) = words.next() {
        let cost = word.chars().count() + usize::from(!result.is_empty());
        if cost > remaining || (cost == remaining && words.peek().is_some()) {
            result.push('…');
            break;
        }
        if !result.is_empty() {
            result.push(' ');
        }
        result.push_str(word);
        remaining -= cost;
    }
    result
}

fn summary(out: &mut String, raw: &Value) {
    if let Some(summary) = raw["overview"].as_str() {
        let text = synopsis_text(summary, SYNOPSIS_LIMIT);
        field(out, "𝐒𝐲𝐧𝐨𝐩𝐬𝐢𝐬", &text, SYNOPSIS_LIMIT);
    }
}

pub(super) fn movie(title: &str, raw: &Value, language: &str) -> String {
    let mut out = "🍿 𝐅𝐢𝐥𝐦 🎞️".to_owned();
    field(&mut out, "𝐓𝐢𝐭𝐫𝐞", title, 256);
    duration(&mut out, raw);
    common(&mut out, raw, language);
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

pub(super) fn series(
    title: &str,
    season: u64,
    episode: u64,
    raw: &Value,
    language: &str,
) -> String {
    let mut out = if notification_series_type(raw) == Some(SeriesType::Anime) {
        "🍿 𝐀𝐧𝐢𝐦𝐞 📺".to_owned()
    } else {
        "🍿 𝐒𝐞́𝐫𝐢𝐞 𝐓𝐕 📺".to_owned()
    };
    let title = with_year(title, raw["year"].as_u64());
    field(&mut out, "𝐓𝐢𝐭𝐫𝐞", &title, 256);
    duration(&mut out, raw);
    common(&mut out, raw, language);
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
    fn synopsis_keeps_words_and_unicode_within_budget() {
        assert_eq!(synopsis_text("déjà vu", 7), "déjà vu");
        assert_eq!(synopsis_text("déjà vu demain", 8), "déjà vu…");
        assert_eq!(
            synopsis_text("e\u{301}té\n世界 demain", 8),
            "e\u{301}té 世界…"
        );
        assert_eq!(synopsis_text("mot\t\n suivant", 20), "mot suivant");
        assert_eq!(synopsis_text("ininterrompu", 4), "…");
        assert_eq!(synopsis_text("mot", 0), "");
        assert_eq!(synopsis_text(" \n\t ", 4), "");
    }

    #[test]
    fn movie_series_and_anime_synopses_end_at_complete_words() {
        let overview = "épisode ".repeat(100);
        let mut raw = json!({"overview":overview});
        let check = |body: String| {
            let text = body.split("𝐒𝐲𝐧𝐨𝐩𝐬𝐢𝐬 : ").last().unwrap();
            assert!(text.ends_with("épisode…"));
            assert!(text.chars().count() <= SYNOPSIS_LIMIT);
        };
        check(movie("Demo", &raw, "fr"));
        check(series("Demo", 1, 2, &raw, "fr"));
        raw["seriesType"] = json!("anime");
        check(series("Demo", 1, 2, &raw, "fr"));
    }

    #[test]
    fn animated_series_heading_matches_notification_category() {
        for genre in ["Anime", "Animation"] {
            let raw = json!({"seriesType":"standard","genres":[genre]});
            assert!(series("Demo", 1, 2, &raw, "fr").starts_with("🍿 𝐀𝐧𝐢𝐦𝐞 📺"));
        }
        let raw = json!({"seriesType":"standard","genres":["Drama"]});
        assert!(series("Demo", 1, 2, &raw, "fr").starts_with("🍿 𝐒𝐞́𝐫𝐢𝐞 𝐓𝐕 📺"));
    }

    #[test]
    fn year_suffix_is_idempotent_without_erasing_title_numbers() {
        let title = "Example (2020) (2020)";
        assert_eq!(with_year(title, Some(2020)), "Example (2020)");
        assert_eq!(with_year("2020", Some(2020)), "2020 (2020)");
        assert_eq!(with_year("Example (1990)", None), "Example (1990)");
    }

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
