use super::super::super::categories::Categories;
use super::*;
use serde::Serialize;

#[path = "arr_codec_wait.rs"]
mod codec_wait;

const MAX_PENDING: usize = 2_000;

#[derive(Clone, Deserialize, Serialize)]
struct Pending {
    item: RecentItem,
    entity: (u64, u64),
    series: Option<u64>,
    timestamp: u64,
}

#[derive(Default, Deserialize, Serialize)]
struct Queue {
    activation: u64,
    #[serde(default)]
    cursor: u64,
    entries: BTreeMap<u64, Pending>,
}

pub(super) struct Incoming {
    pub(super) candidates: Vec<RecentItem>,
    pub(super) entity_ids: BTreeMap<u64, (u64, u64)>,
    pub(super) series_ids: BTreeMap<u64, u64>,
    pub(super) timestamps: BTreeMap<u64, u64>,
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn deliver(
    c: &Shared,
    client: &ArrClient<'_>,
    preferences: &NotificationPreferences,
    source: Source,
    incoming: Incoming,
    categories: &Categories,
    now: u64,
    language: &str,
) -> Result<(), &'static str> {
    let file: JsonFile<Queue> = JsonFile::new(
        c.gotify_file
            .with_file_name(format!("notification-pending-{}.json", source.name())),
    );
    let mut queue = file
        .load_or_default()
        .await
        .map_err(|_| "Notification queue unavailable")?;
    let activation = source.activation(preferences);
    if queue.activation != activation {
        queue = Queue {
            activation,
            ..Queue::default()
        };
    }
    queue
        .entries
        .retain(|_, entry| categories.enabled(&entry.item.kind));
    let ledger = read_ledger(c).await?;
    queue.entries.retain(|_, entry| {
        !ledger
            .records
            .get(&entry.item.id)
            .is_some_and(|record| record.added_at >= entry.item.added_at)
    });
    let mut saturated = false;
    let mut candidates = incoming.candidates;
    candidates.sort_by_key(|item| item.added_at);
    for item in candidates {
        if !categories.enabled(&item.kind)
            || ledger
                .records
                .get(&item.id)
                .is_some_and(|record| record.added_at >= item.added_at)
        {
            continue;
        }
        let id = item.added_at;
        let (Some(entity), Some(timestamp)) =
            (incoming.entity_ids.get(&id), incoming.timestamps.get(&id))
        else {
            return Err("Notification queue metadata missing");
        };
        if !queue.entries.contains_key(&id) && queue.entries.len() >= MAX_PENDING {
            saturated = true;
            continue;
        }
        queue.entries.entry(id).or_insert(Pending {
            item,
            entity: *entity,
            series: incoming.series_ids.get(&id).copied(),
            timestamp: *timestamp,
        });
    }
    ensure_data(c).await?;
    file.save(&queue)
        .await
        .map_err(|_| "Notification queue save failed")?;
    let mut ready = ready_groups(&queue, categories, now);
    let policy = categories.tdarr.as_ref().filter(|v| v.enabled);
    let mut updates = BTreeMap::new();
    let video = !matches!(source, Source::Lidarr) && !ready.is_empty();
    let check = video && policy.is_some() && c.tdarr.read().await.is_some();
    if let Some(policy) = policy.filter(|_| check) {
        updates = codec_wait::filter(client, &mut queue, &mut ready, policy, now).await;
        file.save(&queue)
            .await
            .map_err(|_| "Notification cursor save failed")?;
    }
    // A replacement in an explicit delay window represents an upgrade for the whole group.
    let mut upgrades = BTreeMap::new();
    for (&id, &anchor) in &ready {
        let kind = &queue.entries[&id].item.kind;
        if id != anchor && updates.contains_key(&anchor) && categories.delay(kind) > 0 {
            upgrades.insert(anchor, kind.clone());
        }
    }
    let mut items = Vec::new();
    let mut entities = BTreeMap::new();
    let mut series = BTreeMap::new();
    for (&id, entry) in &queue.entries {
        if let Some(&anchor) = ready.get(&id) {
            let mut item = entry.item.clone();
            if let Some(kind) = upgrades.get(&id) {
                item.kind.clone_from(kind);
            }
            if let Some(update) = updates.get(&anchor) {
                item.title = update.render(&item.title, language);
            }
            items.push(item);
            entities.insert(id, (anchor, 0));
            if let Some(series_id) = entry.series {
                series.insert(id, series_id);
            }
        }
    }
    let latest = super::super::super::categories::file(c)
        .load_or_default()
        .await
        .map_err(|_| "Notification categories unavailable")?;
    if latest != *categories {
        return Err("Notification policy changed");
    }
    let complete =
        arr_dispatch::deliver(c, preferences, items.clone(), &entities, &series, language).await?;
    if complete {
        for item in items {
            queue.entries.remove(&item.added_at);
        }
        file.save(&queue)
            .await
            .map_err(|_| "Notification queue save failed")?;
    }
    if saturated {
        return Err("Notification queue capacity exceeded");
    }
    Ok(())
}

fn ready_groups(queue: &Queue, categories: &Categories, now: u64) -> BTreeMap<u64, u64> {
    let mut anchors: BTreeMap<(u64, u64), &Pending> = BTreeMap::new();
    let mut ready = BTreeMap::new();
    for (&id, entry) in &queue.entries {
        let anchor = anchors.entry(entry.entity).or_insert(entry);
        let upgrade = entry.item.kind.ends_with("_upgrade");
        if !upgrade
            || (categories.delay(&anchor.item.kind) > 0
                && categories.ready(&anchor.item.kind, anchor.timestamp, entry.timestamp))
        {
            *anchor = entry;
        }
        if categories.ready(&anchor.item.kind, anchor.timestamp, now) {
            ready.insert(id, anchor.item.added_at);
        }
    }
    ready
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending(id: u64, timestamp: u64, kind: &str) -> Pending {
        Pending {
            item: RecentItem {
                id: format!("radarr:{id}"),
                title: "Example".into(),
                kind: kind.into(),
                added_at: id,
            },
            entity: (1, 0),
            series: None,
            timestamp,
        }
    }

    #[test]
    fn interleaved_seasons_rotate_without_splitting_the_last_batch() {
        let mut queue = Queue::default();
        for id in 1..=45 {
            let mut entry = pending(id, 100, "episode");
            entry.series = Some((id - 1) % 3 + 1);
            entry.item.title = format!("Example\nSeason : 1\nEpisode : {id}");
            queue.entries.insert(id, entry);
        }
        let ready = ready_groups(&queue, &Categories::default(), 200);
        let first = codec_wait::check_order(&queue, &ready, true);
        assert_eq!(first.len(), 30);
        assert!(first.iter().all(|(_, id, _)| id % 3 != 0));
        queue.cursor = first.last().unwrap().0;
        let restored: Queue = serde_json::from_slice(&serde_json::to_vec(&queue).unwrap()).unwrap();
        let second = codec_wait::check_order(&restored, &ready, true);
        assert_eq!(second.len(), 30);
        assert_eq!(second[0].1, 3);
        assert_eq!(second[14], (3, 45, true));
        let plain = codec_wait::check_order(&restored, &ready, false);
        assert_eq!(plain.len(), 40);
        assert_eq!(plain[0].1, 3);
    }

    #[test]
    fn a_late_mixed_codec_episode_holds_back_the_first_twenty() {
        let mut queue = Queue::default();
        for id in 1..=24 {
            let mut entry = pending(id, 100, "episode");
            entry.entity = (1, id);
            entry.series = Some(1);
            entry.item.title = format!("Example\nSeason : 1\nEpisode : {id}");
            queue.entries.insert(id, entry);
        }
        let policy = serde_json::from_value(serde_json::json!({
            "enabled":true,"groupSeason":true,"codecs":["AV1"],"hours":null,"expiry":"wait"
        }))
        .unwrap();
        let ready = ready_groups(&queue, &Categories::default(), 200);
        let mut updates = BTreeMap::new();
        for id in 1..24 {
            updates.insert(id, codec_wait::Update::default());
        }
        codec_wait::group_seasons(&queue, &ready, &mut updates, &policy, 200);
        assert!(updates.is_empty());
        for id in 1..=24 {
            updates.insert(id, codec_wait::Update::default());
        }
        codec_wait::group_seasons(&queue, &ready, &mut updates, &policy, 300);
        assert_eq!(updates.len(), 24);
    }

    #[test]
    fn season_gate_keeps_other_series_independent() {
        let mut queue = Queue::default();
        for id in 1..=3 {
            let mut entry = pending(id, 100, "episode");
            entry.series = Some(if id == 3 { 2 } else { 1 });
            entry.item.title = format!("Example\nSeason : 1\nEpisode : {id}");
            queue.entries.insert(id, entry);
        }
        let policy = serde_json::from_value(serde_json::json!({
            "enabled":true,"groupSeason":true,"codecs":["AV1"],"hours":1,"expiry":"warn"
        }))
        .unwrap();
        let ready = ready_groups(&queue, &Categories::default(), 200);
        let mut updates = BTreeMap::new();
        for id in [1, 3] {
            updates.insert(id, codec_wait::Update::default());
        }
        codec_wait::group_seasons(&queue, &ready, &mut updates, &policy, 200);
        assert!(!updates.contains_key(&1));
        assert!(updates.contains_key(&3));
    }

    #[test]
    fn season_gate_releases_complete_group_after_queue_restore() {
        let mut queue = Queue::default();
        for id in 1..=12 {
            let mut entry = pending(id, 100, "episode");
            entry.entity = (1, id);
            entry.series = Some(1);
            entry.item.title = format!("Example\nSeason : 1\nEpisode : {id}");
            queue.entries.insert(id, entry);
        }
        let policy = serde_json::from_value(serde_json::json!({
            "enabled":true,"groupSeason":true,"codecs":["AV1"],"hours":6,"expiry":"warn"
        }))
        .unwrap();
        let ready = ready_groups(&queue, &Categories::default(), 200);
        let mut updates = BTreeMap::new();
        for id in [4, 5, 10, 12] {
            updates.insert(id, codec_wait::Update::default());
        }
        codec_wait::group_seasons(&queue, &ready, &mut updates, &policy, 200);
        assert!(updates.is_empty());

        let restored: Queue = serde_json::from_slice(&serde_json::to_vec(&queue).unwrap()).unwrap();
        for id in 1..=12 {
            updates.insert(id, codec_wait::Update::default());
        }
        codec_wait::group_seasons(&restored, &ready, &mut updates, &policy, 300);
        assert_eq!(updates.len(), 12);
    }

    #[tokio::test]
    async fn pending_queue_preserves_cursor_and_event_after_disk_reload() {
        let dir = std::env::temp_dir().join(format!(
            "vision-pending-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let path = dir.join("pending.json");
        let queue = Queue {
            activation: 100,
            cursor: 42,
            entries: BTreeMap::from([(42, pending(42, 100, "movie"))]),
        };
        JsonFile::new(path.clone()).save(&queue).await.unwrap();
        let restored: Queue = JsonFile::new(path).load_or_default().await.unwrap();
        assert_eq!(restored.activation, 100);
        assert_eq!(restored.cursor, 42);
        assert_eq!(restored.entries[&42].timestamp, 100);
        assert_eq!(restored.entries[&42].entity, (1, 0));
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }

    #[test]
    fn season_gate_keeps_unexpired_members_waiting_after_partial_expiry() {
        let mut queue = Queue::default();
        for (id, timestamp) in [(1, 100), (2, 200), (3, 300)] {
            let mut entry = pending(id, timestamp, "episode");
            entry.entity = (1, id);
            entry.series = Some(1);
            entry.item.title = format!("Example\nSeason : 1\nEpisode : {id}");
            queue.entries.insert(id, entry);
        }
        let policy = serde_json::from_value(serde_json::json!({
            "enabled":true,"groupSeason":true,"codecs":["AV1"],"hours":1,"expiry":"warn"
        }))
        .unwrap();
        let ready = ready_groups(&queue, &Categories::default(), 3700);
        let mut updates = BTreeMap::new();
        for id in [1, 2] {
            updates.insert(id, codec_wait::Update::default());
        }
        codec_wait::group_seasons(&queue, &ready, &mut updates, &policy, 3700);
        assert_eq!(updates.keys().copied().collect::<Vec<_>>(), vec![1]);
    }

    #[test]
    fn replacement_inside_window_is_ready_with_original_after_restore() {
        let categories: Categories =
            serde_json::from_value(serde_json::json!({"movies":{"delayMinutes":60}})).unwrap();
        let queue = Queue {
            activation: 1,
            cursor: 0,
            entries: BTreeMap::from([
                (1, pending(1, 100, "movie")),
                (2, pending(2, 200, "movie_upgrade")),
                (3, pending(3, 3800, "movie_upgrade")),
            ]),
        };
        let restored: Queue = serde_json::from_slice(&serde_json::to_vec(&queue).unwrap()).unwrap();
        assert_eq!(
            ready_groups(&restored, &Categories::default(), 7400),
            BTreeMap::from([(1, 1), (2, 1), (3, 1)])
        );
        assert!(ready_groups(&restored, &categories, 3699).is_empty());
        assert_eq!(
            ready_groups(&restored, &categories, 3700),
            BTreeMap::from([(1, 1), (2, 1)])
        );
        assert_eq!(
            ready_groups(&restored, &categories, 7400),
            BTreeMap::from([(1, 1), (2, 1), (3, 3)])
        );
    }
}

#[cfg(test)]
#[path = "arr_pending_http_tests.rs"]
mod http_tests;
