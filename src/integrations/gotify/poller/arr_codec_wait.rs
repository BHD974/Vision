//! Check the current ARR file, never the release title or Tdarr job state.
use super::*;
use crate::gotify::categories::{CodecWait, Expiry};
use serde_json::Value;
use std::time::Duration;

const MAX_CHECKS: usize = 40;

#[derive(Default)]
pub(super) struct Update {
    file: Option<Value>,
    warn: bool,
}

fn warning(language: &str) -> &'static str {
    match language {
        "fr" => "Délai atteint, codec autorisé non confirmé.",
        "de" => "Wartezeit abgelaufen, erlaubter Codec nicht bestätigt.",
        "es" => "Tiempo agotado, códec permitido sin confirmar.",
        "it" => "Tempo scaduto, codec consentito non confermato.",
        _ => "Wait expired, allowed codec not confirmed.",
    }
}

fn last_known(language: &str) -> &'static str {
    match language {
        "fr" => "Dernières données connues",
        "de" => "Zuletzt bekannte Daten",
        "es" => "Últimos datos conocidos",
        "it" => "Ultimi dati noti",
        _ => "Last known data",
    }
}

fn technical_label(label: &str) -> bool {
    matches!(
        label,
        "𝐑𝐞́𝐬𝐨𝐥𝐮𝐭𝐢𝐨𝐧"
            | "𝐂𝐨𝐝𝐞𝐜"
            | "𝐋𝐚𝐧𝐠𝐮𝐞𝐬"
            | "Resolution"
            | "Codec"
            | "Languages"
            | "Resolución"
            | "Códec"
            | "Idiomas"
            | "Auflösung"
            | "Sprachen"
            | "Risoluzione"
            | "Lingue"
    )
}

fn completion_label(line: &str) -> bool {
    ["fr", "en", "es", "de", "it"]
        .iter()
        .any(|lang| crate::i18n::translate(lang, "notification.season.complete") == line)
}

impl Update {
    pub(super) fn render(&self, title: &str, language: &str) -> String {
        let mut lines = Vec::new();
        for line in title.lines() {
            if line.starts_with('✓') && completion_label(line) {
                if self.file.is_some() {
                    let label = crate::i18n::translate(language, "notification.season.complete");
                    lines.push(format!("{} — {label}", last_known(language)));
                }
                continue;
            }
            let technical = line
                .split_once(" : ")
                .is_some_and(|(key, _)| technical_label(key));
            if !technical {
                lines.push(line.to_owned());
            } else if self.file.is_none() {
                lines.push(format!("{} — {line}", last_known(language)));
            }
        }
        let mut result = String::new();
        if let Some(file) = &self.file {
            let fields = arr_metadata::arr_media_info::fields(file, language);
            let fields = arr_metadata::localize_fields(&fields, language);
            result.push_str(fields.trim());
        }
        if self.warn {
            result.push_str("\n⚠ ");
            result.push_str(warning(language));
        }
        let body = lines.join("\n");
        if result.is_empty() {
            body
        } else {
            format!("{result}\n{body}")
        }
    }
}

fn decide(policy: &CodecWait, codec: Option<&str>, elapsed: u64) -> Option<bool> {
    if codec.is_some_and(|name| policy.codecs.iter().any(|v| v == name)) {
        return Some(false);
    }
    if elapsed < policy.hours?.saturating_mul(3600) {
        return None;
    }
    match policy.expiry {
        Expiry::Send => Some(false),
        Expiry::Warn => Some(true),
        Expiry::Wait => None,
    }
}

async fn current(client: &ArrClient<'_>, entity: (u64, u64)) -> Option<Value> {
    let (parent, episode) = entity;
    if parent == 0 {
        return None;
    }
    let (kind, id, key, resource, owner) = if episode == 0 {
        ("movie", parent, "movieFileId", "moviefile", "movieId")
    } else {
        (
            "episode",
            episode,
            "episodeFileId",
            "episodefile",
            "seriesId",
        )
    };
    let path = format!("/api/v3/{kind}/{id}");
    let row: Value = client.get_json(&path, ERRORS).await.ok()?;
    let mismatch = episode != 0 && row["seriesId"] != parent;
    if row["id"] != id || row["hasFile"] != true || mismatch {
        return None;
    }
    let file_id = row[key].as_u64().filter(|n| *n > 0)?;
    let path = format!("/api/v3/{resource}/{file_id}");
    let file: Value = client.get_json(&path, ERRORS).await.ok()?;
    if file["id"] != file_id || file[owner] != parent || file["size"].as_u64()? == 0 {
        return None;
    }
    Some(file)
}

const CONCURRENT_CHECKS: usize = 5;
const PASS_TIMEOUT: Duration = Duration::from_secs(12);
const FILE_TIMEOUT: Duration = Duration::from_secs(3);

async fn inspect(
    client: &ArrClient<'_>,
    entry: Option<&Pending>,
    deadline: tokio::time::Instant,
) -> Option<Value> {
    let entry = entry?;
    if entry.series.is_some() && entry.entity.1 == 0 {
        return None;
    }
    let limit = deadline.min(tokio::time::Instant::now() + FILE_TIMEOUT);
    tokio::time::timeout_at(limit, current(client, entry.entity))
        .await
        .ok()
        .flatten()
}

/// Bounds concurrent file checks and retains only eligible notifications.
pub(super) async fn filter(
    client: &ArrClient<'_>,
    queue: &mut Queue,
    ready: &mut BTreeMap<u64, u64>,
    policy: &CodecWait,
    now: u64,
) -> BTreeMap<u64, Update> {
    let deadline = tokio::time::Instant::now() + PASS_TIMEOUT;
    filter_until(client, queue, ready, policy, now, deadline).await
}

async fn filter_until(
    client: &ArrClient<'_>,
    queue: &mut Queue,
    ready: &mut BTreeMap<u64, u64>,
    policy: &CodecWait,
    now: u64,
    deadline: tokio::time::Instant,
) -> BTreeMap<u64, Update> {
    use tokio::time::Instant;
    let anchors = check_order(queue, ready, policy.group_season);
    let mut updates = BTreeMap::new();
    let mut first_batch = None;
    let mut waves = anchors.chunks(CONCURRENT_CHECKS);
    while let Some(batch) = waves.next() {
        let start = Instant::now();
        if start >= deadline {
            break;
        }
        // Reserve time for later waves and redistribute unused time after fast reads.
        let remaining = (waves.len() + 1) as u32;
        let deadline = start + (deadline - start) / remaining;
        let mut entries = batch.iter().map(|(_, id, _)| &queue.entries[id]);
        let (a, b, c, d, e) = tokio::join!(
            inspect(client, entries.next(), deadline),
            inspect(client, entries.next(), deadline),
            inspect(client, entries.next(), deadline),
            inspect(client, entries.next(), deadline),
            inspect(client, entries.next(), deadline),
        );
        for (&(cursor, anchor, last), file) in batch.iter().zip([a, b, c, d, e]) {
            if *first_batch.get_or_insert(cursor) == cursor || last {
                queue.cursor = cursor;
            }
            let entry = &queue.entries[&anchor];
            let codec = file
                .as_ref()
                .and_then(|row| row["mediaInfo"]["videoCodec"].as_str())
                .and_then(arr_metadata::arr_media_info::codec);
            if let Some(warn) = decide(policy, codec, now.saturating_sub(entry.timestamp)) {
                updates.insert(anchor, Update { file, warn });
            }
        }
    }
    if policy.group_season {
        group_seasons(queue, ready, &mut updates, policy, now);
    }
    ready.retain(|_, anchor| updates.contains_key(anchor));
    updates
}

fn season(entry: &Pending) -> Option<(u64, u64)> {
    let series = entry.series?;
    let number = entry.item.title.lines().find_map(|line| {
        let (label, value) = line.split_once(" : ")?;
        match label {
            "𝐒𝐚𝐢𝐬𝐨𝐧" | "Season" | "Stagione" | "Temporada" | "Staffel" => {
                value.parse().ok()
            }
            _ => None,
        }
    })?;
    Some((series, number))
}

fn season_batches(queue: &Queue, ready: &BTreeMap<u64, u64>) -> Vec<Vec<u64>> {
    let mut groups = BTreeMap::<_, Vec<u64>>::new();
    for (&id, entry) in &queue.entries {
        if let Some(key) = season(entry) {
            let anchor = ready.get(&id).copied().unwrap_or(id);
            groups.entry(key).or_default().push(anchor);
        }
    }
    let mut batches = Vec::new();
    for mut group in groups.into_values() {
        group.sort_unstable();
        group.dedup();
        batches.extend(group.chunks(MAX_CHECKS).map(<[u64]>::to_vec));
    }
    batches
}

/// Keeps a pending season together even when unrelated imports interleave its IDs.
pub(super) fn check_order(
    queue: &Queue,
    ready: &BTreeMap<u64, u64>,
    grouped: bool,
) -> Vec<(u64, u64, bool)> {
    let mut remaining: std::collections::BTreeSet<_> = ready.values().copied().collect();
    let mut batches = BTreeMap::new();
    if grouped {
        for mut batch in season_batches(queue, ready) {
            batch.retain(|id| remaining.remove(id));
            if let Some(&first) = batch.first() {
                batches.insert(first, batch);
            }
        }
    }
    for id in remaining {
        batches.insert(id, vec![id]);
    }
    let mut batches: Vec<_> = batches.into_iter().collect();
    let start = batches.partition_point(|(first, _)| *first <= queue.cursor);
    batches.rotate_left(start);
    let mut order = Vec::new();
    for (cursor, batch) in batches {
        if order.len() + batch.len() > MAX_CHECKS {
            break;
        }
        let last = batch.len() - 1;
        for (index, id) in batch.into_iter().enumerate() {
            order.push((cursor, id, index == last));
        }
    }
    order
}

/// Holds back incomplete groups until compliance or the individual expiry deadline.
pub(super) fn group_seasons(
    queue: &Queue,
    ready: &BTreeMap<u64, u64>,
    updates: &mut BTreeMap<u64, Update>,
    policy: &CodecWait,
    now: u64,
) {
    for batch in season_batches(queue, ready) {
        if batch.iter().all(|id| updates.contains_key(id)) {
            continue;
        }
        for id in batch {
            let elapsed = now.saturating_sub(queue.entries[&id].timestamp);
            if decide(policy, None, elapsed).is_none() {
                updates.remove(&id);
            }
        }
    }
}

#[cfg(test)]
#[path = "arr_deadline_tests.rs"]
mod deadline_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacement_removes_technical_fields_in_every_previous_language() {
        let update = Update {
            file: Some(serde_json::json!({"mediaInfo":{"videoCodec":"AV1"}})),
            warn: false,
        };
        for lang in ["fr", "it", "en", "es", "de"] {
            let mut title = String::from("Example");
            for field in ["resolution", "codec", "languages"] {
                let key = format!("notification.field.{field}");
                let label = crate::i18n::translate(lang, &key);
                title.push_str(&format!("\n{label} : obsolete"));
            }
            let text = update.render(&title, "fr");
            assert!(text.contains("AV1"));
            assert!(!text.contains("obsolete"));
        }
    }

    #[test]
    fn current_episode_does_not_certify_an_entire_season() {
        let title = "Example\n✓ Season finished and complete";
        let missing = Update::default().render(title, "fr");
        assert_eq!(missing, "Example");
        let current = Update {
            file: Some(serde_json::json!({"mediaInfo":{"videoCodec":"AV1"}})),
            warn: false,
        };
        let text = current.render(title, "fr");
        assert!(text.contains("Dernières données connues — ✓ Saison terminée et complète"));
        assert!(!text.contains("Season finished"));
    }

    #[test]
    fn expired_warning_does_not_claim_unverified_codec() {
        let title = "Example\n𝐂𝐨𝐝𝐞𝐜 : H264";
        let update = Update {
            file: None,
            warn: true,
        };
        let rendered = update.render(title, "fr");
        assert!(rendered.contains("Example"));
        assert!(rendered.contains("Délai atteint"));
        assert!(rendered.contains("Dernières données connues — 𝐂𝐨𝐝𝐞𝐜 : H264"));
        assert!(!rendered.contains("AV1"));
    }

    #[test]
    fn normal_expiry_labels_stale_metadata_without_triggering_a_warning() {
        for language in ["fr", "it", "en", "es", "de"] {
            let title = "Example\n𝐂𝐨𝐝𝐞𝐜 : H264";
            let rendered = Update::default().render(title, language);
            assert!(rendered.contains(last_known(language)));
            assert!(!rendered.contains('⚠'));
            assert!(rendered.contains("Example"));
        }
    }

    #[test]
    fn missing_metadata_never_counts_as_compliance() {
        let mut policy = CodecWait {
            enabled: true,
            codecs: vec!["AV1".into(), "H265".into()],
            hours: Some(6),
            expiry: Expiry::Warn,
            group_season: true,
        };
        assert_eq!(decide(&policy, None, 21599), None);
        assert_eq!(decide(&policy, Some("H264"), 21600), Some(true));
        assert_eq!(decide(&policy, Some("H265"), 0), Some(false));
        policy.expiry = Expiry::Wait;
        assert_eq!(decide(&policy, None, u64::MAX), None);
        policy.expiry = Expiry::Send;
        assert_eq!(decide(&policy, None, 21600), Some(false));
        policy.hours = None;
        assert_eq!(decide(&policy, None, u64::MAX), None);
    }
}
