use super::{ensure_data, ledger_file, DeliveryOutcome, RecentItem, Shared};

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

fn spaced(body: &str) -> String {
    body.lines()
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n\nㅤ\n\n")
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
        return (title(&items[0].kind, language), spaced(&body));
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
    fn spacing_preserves_artwork_and_episode_ranges() {
        assert_eq!(
            spaced("Titre\n06-10\n\n![Affiche](https://image.tmdb.org/a.jpg)"),
            "Titre\n\nㅤ\n\n06-10\n\nㅤ\n\n![Affiche](https://image.tmdb.org/a.jpg)"
        );
    }

    #[test]
    fn paragraph_spacing_matches_requested_template() {
        assert_eq!(
            spaced("🍿 Anime\nTitre\nDurée"),
            "🍿 Anime\n\nㅤ\n\nTitre\n\nㅤ\n\nDurée"
        );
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
            "Nouvel épisode anime : Episode 1\n\nㅤ\n\nÉpisode amélioré : Episode 2"
        );
        assert_eq!(message(&items[..1]).0, "Vision · Nouvel épisode anime");
    }
}
