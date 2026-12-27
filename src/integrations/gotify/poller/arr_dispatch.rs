use super::super::super::post_message;
use super::{
    arr_batches, arr_coalesce, ensure_data, ledger_file, preferences_file, read_ledger,
    DeliveryOutcome, NotificationPreferences, RecentItem, Shared, MAX_BATCH,
};
use std::collections::BTreeMap;

pub(super) async fn reserve(
    c: &Shared,
    events: &[RecentItem],
) -> Result<Vec<RecentItem>, &'static str> {
    let _guard = c.recent_plex_lock.lock().await;
    let file = ledger_file(c);
    let mut ledger = file
        .load_or_default()
        .await
        .map_err(|_| "ARR ledger unavailable")?;
    ledger.mark_interrupted();
    let chosen = ledger.plan_limited(events, events.len());
    ledger.mark(&chosen, DeliveryOutcome::Sending);
    ensure_data(c).await?;
    file.save(&ledger)
        .await
        .map_err(|_| "ARR ledger save failed")?;
    Ok(chosen)
}

pub(super) async fn finish(
    c: &Shared,
    events: &[RecentItem],
    outcome: DeliveryOutcome,
) -> Result<(), &'static str> {
    let _guard = c.recent_plex_lock.lock().await;
    let file = ledger_file(c);
    let mut ledger = file
        .load_or_default()
        .await
        .map_err(|_| "ARR ledger unavailable")?;
    ledger.mark(events, outcome);
    file.save(&ledger)
        .await
        .map_err(|_| "ARR ledger save failed")
}

pub(super) async fn deliver(
    c: &Shared,
    preferences: &NotificationPreferences,
    mut candidates: Vec<RecentItem>,
    entity_ids: &BTreeMap<u64, (u64, u64)>,
    series_ids: &BTreeMap<u64, u64>,
    language: &str,
) -> Result<bool, &'static str> {
    let categories = super::super::super::categories::file(c)
        .load_or_default()
        .await
        .map_err(|_| "Notification categories unavailable")?;
    let mut sent = 0;
    let mut complete = true;
    let batch_size = if preferences.group_notifications {
        usize::from(preferences.summary_items).clamp(1, MAX_BATCH)
    } else {
        1
    };
    let ledger = read_ledger(c).await?;
    candidates.retain(|item| {
        !ledger
            .records
            .get(&item.id)
            .is_some_and(|record| record.added_at >= item.added_at)
    });
    let (representatives, originals) = arr_coalesce::coalesce(&candidates, entity_ids);
    for batch in arr_batches::batches(&representatives, batch_size, series_ids) {
        if sent + batch.len() > MAX_BATCH {
            complete = false;
            break;
        }
        let active = {
            let _guard = c.notification_preferences_lock.lock().await;
            preferences_file(c)
                .load_or_default()
                .await
                .map_err(|_| "ARR preferences unavailable")?
        };
        if !active.enabled || !active.delivery_enabled || active != *preferences {
            complete = false;
            break;
        }
        let events: Vec<_> = batch
            .iter()
            .flat_map(|item| originals[&item.added_at].iter().cloned())
            .collect();
        let selected = reserve(c, &events).await?;
        if selected.is_empty() {
            continue;
        }
        let (messages, _) = arr_coalesce::coalesce(&selected, entity_ids);
        sent += messages.len();
        let (title, message) = localized_message(&messages, language);
        let priority = messages
            .iter()
            .map(|item| categories.priority(&item.kind, preferences.priority))
            .max()
            .unwrap_or(preferences.priority);
        let outcome = if post_message(c, &title, &message, priority).await.is_ok() {
            DeliveryOutcome::Confirmed
        } else {
            DeliveryOutcome::Uncertain
        };
        finish(c, &selected, outcome).await?;
        if outcome == DeliveryOutcome::Uncertain {
            complete = false;
            break;
        }
    }
    Ok(complete)
}

fn spaced(body: &str) -> String {
    let separator = if body.contains("![Affiche](https://") {
        "  \n"
    } else {
        "\n"
    };
    body.lines()
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<_>>()
        .join(separator)
}

#[cfg(test)]
pub(super) fn message(items: &[RecentItem]) -> (String, String) {
    localized_message(items, "fr")
}

fn title(kind: &str, language: &str) -> String {
    if language == "fr" {
        return super::arr_classify::message_title(kind).to_owned();
    }
    let key = format!("notification.title.{kind}");
    let value = crate::i18n::translate(language, &key);
    let value = if value == key {
        crate::i18n::translate(language, "notification.title.fallback")
    } else {
        value
    };
    format!("Vision · {value}")
}

pub(super) fn localized_message(items: &[RecentItem], language: &str) -> (String, String) {
    if let [item] = items {
        return (title(&item.kind, language), spaced(&item.title));
    }
    if let Some(body) = super::arr_batches::combined(items) {
        let heading = match (language, items[0].kind.as_str()) {
            ("fr", "anime_episode") => "Vision · Nouveaux épisodes anime".into(),
            ("fr", "anime_episode_upgrade") => "Vision · Épisodes anime améliorés".into(),
            ("fr", "episode") => "Vision · Nouveaux épisodes".into(),
            ("fr", "episode_upgrade") => "Vision · Épisodes améliorés".into(),
            ("en", "episode") => "Vision · New episodes".into(),
            ("en", "episode_upgrade") => "Vision · Upgraded episodes".into(),
            ("en", "anime_episode") => "Vision · New anime episodes".into(),
            ("en", "anime_episode_upgrade") => "Vision · Upgraded anime episodes".into(),
            ("es", "episode") => "Vision · Nuevos episodios".into(),
            ("es", "episode_upgrade") => "Vision · Episodios mejorados".into(),
            ("es", "anime_episode") => "Vision · Nuevos episodios de anime".into(),
            ("es", "anime_episode_upgrade") => "Vision · Episodios de anime mejorados".into(),
            ("it", "episode") => "Vision · Nuovi episodi".into(),
            ("it", "episode_upgrade") => "Vision · Episodi migliorati".into(),
            ("it", "anime_episode") => "Vision · Nuovi episodi anime".into(),
            ("it", "anime_episode_upgrade") => "Vision · Episodi anime migliorati".into(),
            ("de", "episode") => "Vision · Neue Episoden".into(),
            ("de", "episode_upgrade") => "Vision · Verbesserte Episoden".into(),
            ("de", "anime_episode") => "Vision · Neue Anime-Episoden".into(),
            ("de", "anime_episode_upgrade") => "Vision · Verbesserte Anime-Episoden".into(),
            _ => title(&items[0].kind, language),
        };
        return (heading, spaced(&body));
    }
    let noun = match language {
        "fr" | "en" => "imports",
        "it" => "importazioni",
        "de" => "Importe",
        "es" => "importaciones",
        _ => "imports",
    };
    let heading = format!("Vision · {} {noun}", items.len());
    let message = items
        .iter()
        .map(|item| {
            let category = title(&item.kind, language);
            let category = category.strip_prefix("Vision · ").unwrap_or(&category);
            format!("{category} : {}", item.title)
        })
        .collect::<Vec<_>>()
        .join("\n");
    (heading, spaced(&message))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grouped_anime_upgrade_titles_are_plural_in_all_languages() {
        let items: Vec<_> = (1..=2)
            .map(|id| RecentItem {
                id: format!("sonarr:{id}"),
                title: format!("Example\nSeason : 1\nEpisode : {id}"),
                kind: "anime_episode_upgrade".into(),
                added_at: id,
            })
            .collect();
        for (language, expected) in [
            ("fr", "Épisodes anime améliorés"),
            ("en", "Upgraded anime episodes"),
            ("es", "Episodios de anime mejorados"),
            ("it", "Episodi anime migliorati"),
            ("de", "Verbesserte Anime-Episoden"),
        ] {
            let (heading, body) = localized_message(&items, language);
            assert_eq!(heading, format!("Vision · {expected}"));
            assert!(body.contains("01-02"));
        }
    }

    #[test]
    fn spacing_preserves_artwork_and_episode_ranges() {
        assert_eq!(
            spaced("Titre\n06-10\n\n![Affiche](https://image.tmdb.org/a.jpg)"),
            "Titre  \n06-10  \n![Affiche](https://image.tmdb.org/a.jpg)"
        );
    }

    #[test]
    fn grouped_episode_payload_has_one_compact_poster_in_every_language() {
        let url = "https://artworks.thetvdb.com/banners/v4/series/1/posters/abc.jpg";
        for language in ["fr", "en", "es", "it", "de"] {
            let label = crate::i18n::translate(language, "notification.field.episode");
            let items: Vec<_> = (6..=10)
                .map(|id| RecentItem {
                    id: format!("sonarr:{id}"),
                    title: format!("Series\nSeason : 1\n{label} : {id:02}\n![Affiche]({url})"),
                    kind: "anime_episode".into(),
                    added_at: id,
                })
                .collect();
            let (title, body) = localized_message(&items, language);
            let payload = crate::gotify::message_payload(&title, &body, 7);
            let value = serde_json::to_value(payload).unwrap();
            let message = value["message"].as_str().unwrap();
            assert!(message.contains("06-10"));
            assert_eq!(message.matches("![Affiche](").count(), 1);
            assert!(message.contains("abc_t.jpg)"));
            assert!(message.contains(&format!("[Affiche originale]({url})")));
            assert!(!message.contains("[!["));
            assert_eq!(value["priority"], 7);
            assert_eq!(
                value["extras"]["client::display"]["contentType"],
                "text/markdown"
            );
        }
    }

    #[test]
    fn plain_text_uses_single_line_breaks() {
        assert_eq!(spaced("🍿 Anime\nTitre\nDurée"), "🍿 Anime\nTitre\nDurée");
    }

    #[test]
    fn grouped_messages_preserve_import_categories() {
        let items = [
            RecentItem {
                id: "sonarr:1".into(),
                title: "Episode 1".into(),
                kind: "anime_episode".into(),
                added_at: 1,
            },
            RecentItem {
                id: "sonarr:2".into(),
                title: "Episode 2".into(),
                kind: "episode_upgrade".into(),
                added_at: 2,
            },
        ];
        let (title, body) = message(&items);
        assert_eq!(title, "Vision · 2 imports");
        assert_eq!(
            body,
            "Nouvel épisode anime : Episode 1\nÉpisode amélioré : Episode 2"
        );
        assert_eq!(message(&items[..1]).0, "Vision · Nouvel épisode anime");
    }
}
