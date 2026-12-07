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

pub(super) fn message(items: &[RecentItem]) -> (String, String) {
    if let [item] = items {
        return (
            super::arr_classify::message_title(&item.kind).to_owned(),
            spaced(&item.title),
        );
    }
    if let Some(body) = super::arr_batches::combined(items) {
        return (
            super::arr_classify::message_title(&items[0].kind).to_owned(),
            spaced(&body),
        );
    }
    let title = format!("Vision · {} imports", items.len());
    let message = items
        .iter()
        .map(|item| {
            let category = super::arr_classify::message_title(&item.kind);
            let category = category.strip_prefix("Vision · ").unwrap_or(category);
            format!("{category} : {}", item.title)
        })
        .collect::<Vec<_>>()
        .join("\n");
    (title, spaced(&message))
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
