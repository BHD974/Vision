use serde_json::Value;

// Prowlarr's protocol is commonly a numeric enum (1=Usenet, 2=torrent).
// Normalize it before applying seeders filters and cross-source deduplication.
pub(crate) fn prowlarr_protocol(value: Option<&Value>) -> Option<&'static str> {
    match value {
        Some(Value::Number(n)) if n.as_u64() == Some(1) => Some("usenet"),
        Some(Value::Number(n)) if n.as_u64() == Some(2) => Some("torrent"),
        Some(Value::String(s)) if s.eq_ignore_ascii_case("usenet") => Some("usenet"),
        Some(Value::String(s)) if s.eq_ignore_ascii_case("torrent") => Some("torrent"),
        _ => None,
    }
}
// A title is only a clue, never proof that a special matches a release.
// Token boundaries avoid matching short titles inside unrelated words.
pub(crate) fn special_title_clues(
    release_title: &str,
    episode_title: &str,
    series_title: &str,
    alternate_titles: &[String],
) -> Vec<&'static str> {
    fn tokens(s: &str) -> Vec<String> {
        // Common release separators and punctuation do not change title identity.
        // Keep Unicode letters so Japanese, accented French and other scripts survive.
        let normalized = s.to_lowercase().replace(['’', '\''], "");
        normalized
            .split(|c: char| !c.is_alphanumeric())
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
            .collect()
    }
    fn contains_phrase(haystack: &[String], needle: &[String]) -> bool {
        !needle.is_empty()
            && haystack
                .windows(needle.len())
                .any(|window| window == needle)
    }
    fn distinctive_title(tokens: &[String]) -> bool {
        let count = tokens.iter().map(|t| t.chars().count()).sum::<usize>();
        // CJK titles are often meaningful with fewer characters than Latin titles.
        // Require at least three CJK ideographs, not merely any non-ASCII letters.
        let cjk=tokens.iter().flat_map(|t|t.chars()).filter(|c|{
            matches!(*c,'\u{3400}'..='\u{4dbf}'|'\u{4e00}'..='\u{9fff}'|'\u{f900}'..='\u{faff}')
        }).count();
        count >= 6 || cjk >= 3
    }
    let release = tokens(release_title);
    let episode = tokens(episode_title);
    let series = tokens(series_title);
    let mut clues = Vec::new();
    // A generic or one-character episode title is too weak to classify.
    if distinctive_title(&episode) && contains_phrase(&release, &episode) {
        clues.push("episode_title");
    }
    if distinctive_title(&series) && contains_phrase(&release, &series) {
        clues.push("series_title");
    }
    if alternate_titles.iter().any(|title| {
        let alternative = tokens(title);
        distinctive_title(&alternative) && contains_phrase(&release, &alternative)
    }) {
        clues.push("alternate_series_title");
    }
    clues
}
// Exact S00E## / 0x## markers are useful clues but never proof of identity.
// Token boundaries avoid confusing S00E01 with S00E010.
pub(crate) fn special_episode_number_clue(release_title: &str, episode_number: u64) -> bool {
    if episode_number == 0 || episode_number > 9999 {
        return false;
    }
    let tokens: Vec<String> = release_title
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .collect();
    // Match only explicit season-zero notation. Never treat a bare E01, 01,
    // OVA 01, or S01E01 as evidence of Sonarr's special episode number.
    tokens.iter().enumerate().any(|(i, token)| {
        if let Some(rest) = token.strip_prefix("s00e") {
            return rest.parse::<u64>().ok() == Some(episode_number);
        }
        if let Some(rest) = token.strip_prefix("0x") {
            return rest.parse::<u64>().ok() == Some(episode_number);
        }
        // Handle indexers separating season and episode with dots or spaces.
        if token == "s00"
            && tokens.get(i + 1).is_some_and(|next| {
                next.strip_prefix('e').and_then(|n| n.parse::<u64>().ok()) == Some(episode_number)
            })
        {
            return true;
        }
        if token == "s00"
            && tokens.get(i + 1).is_some_and(|next| next == "e")
            && tokens
                .get(i + 2)
                .is_some_and(|next| next.parse::<u64>().ok() == Some(episode_number))
        {
            return true;
        }
        if token == "0"
            && tokens.get(i + 1).is_some_and(|next| next == "x")
            && tokens
                .get(i + 2)
                .is_some_and(|next| next.parse::<u64>().ok() == Some(episode_number))
        {
            return true;
        }
        // Avoid matching a token that merely contains the number.
        false
    })
}
// Prowlarr discovery for specials published as films, animation or TV releases.
// Candidates are deliberately unverified and never passed to Sonarr's grab API.
pub(crate) fn special_search_queries(
    episode_title: &str,
    series_title: &str,
    alternate_titles: &[String],
) -> Vec<String> {
    let episode_title = episode_title.trim();
    let series_title = series_title.trim();
    let mut queries = Vec::<String>::new();
    let mut seen = std::collections::HashSet::<String>::new();
    let mut add = |q: &str| {
        let q = q.trim();
        if !q.is_empty() && q.len() <= 200 && seen.insert(q.to_lowercase()) {
            queries.push(q.to_string());
        }
    };
    add(episode_title);
    if !series_title.is_empty() && !episode_title.is_empty() {
        add(&format!("{series_title} {episode_title}"));
    }
    add(series_title);
    for alternate in alternate_titles.iter().take(2) {
        let alternate = alternate.trim();
        if !episode_title.is_empty() && !alternate.is_empty() {
            add(&format!("{alternate} {episode_title}"));
        }
    }
    for alternate in alternate_titles {
        add(alternate);
    }
    queries
}
// Read-only Prowlarr season discovery. Candidate titles are not authoritative
// season-pack identities and Prowlarr GUIDs must never be sent to Sonarr.
pub(crate) fn season_query(series_title: &str, season: u64) -> Option<String> {
    let title = series_title.trim();
    if title.is_empty() || title.len() > 180 || season > 999 {
        return None;
    }
    Some(format!("{title} S{season:02}"))
}
// Ordinary episode discovery is deliberately read-only. A matching search
// phrase is not proof that a Prowlarr release belongs to this Sonarr episode.
pub(crate) fn episode_query(series_title: &str, season: u64, episode: u64) -> Option<String> {
    let title = series_title.trim();
    if title.is_empty()
        || title.len() > 180
        || season == 0
        || season > 999
        || episode == 0
        || episode > 999
    {
        return None;
    }
    Some(format!("{title} S{season:02}E{episode:02}"))
}
// Prowlarr may return fuzzy matches for a query. Only display titles with
// an explicit episode marker; this is still not proof of a Sonarr match.
pub(crate) fn title_has_episode_marker(title: &str, season: u64, episode: u64) -> bool {
    if season == 0 || season > 999 || episode == 0 || episode > 999 {
        return false;
    }
    let lower = title.to_ascii_lowercase();
    let markers = [
        format!("s{season:02}e{episode:02}"),
        format!("{season}x{episode:02}"),
    ];
    markers.iter().any(|marker| {
        lower.match_indices(marker).any(|(start, _)| {
            let before = lower[..start].chars().next_back();
            let after = lower[start + marker.len()..].chars().next();
            !before.is_some_and(|c| c.is_ascii_alphanumeric())
                && !after.is_some_and(|c| c.is_ascii_alphanumeric())
        })
    })
}
