use super::RecentItem;
use std::collections::BTreeMap;

type Groups = BTreeMap<u64, Vec<RecentItem>>;

// Only unsent events from the same source and exact entity may be combined.
// Preserve the first category, but use the last import's metadata and identity.
pub(super) fn coalesce(
    items: &[RecentItem],
    entities: &BTreeMap<u64, (u64, u64)>,
) -> (Vec<RecentItem>, Groups) {
    let mut ordered = items.to_vec();
    ordered.sort_by_key(|item| item.added_at);
    let mut groups: Vec<Vec<RecentItem>> = Vec::new();
    let mut latest: BTreeMap<(u64, u64), usize> = BTreeMap::new();
    for item in ordered {
        let entity = entities.get(&item.added_at).copied();
        let upgrade = matches!(
            item.kind.as_str(),
            "movie_upgrade" | "episode_upgrade" | "anime_episode_upgrade" | "music_upgrade"
        );
        if let Some(index) = entity
            .and_then(|key| latest.get(&key).copied())
            .filter(|_| upgrade)
        {
            let group: &mut Vec<RecentItem> = &mut groups[index];
            group.push(item);
        } else {
            if let Some(key) = entity {
                latest.insert(key, groups.len());
            }
            groups.push(vec![item]);
        }
    }
    let mut representatives = Vec::new();
    let mut originals = BTreeMap::new();
    for group in groups {
        let mut item = group.last().expect("nonempty group").clone();
        item.kind = group[0].kind.clone();
        originals.insert(item.added_at, group);
        representatives.push(item);
    }
    representatives.sort_by_key(|item| item.added_at);
    (representatives, originals)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: u64, kind: &str) -> RecentItem {
        RecentItem {
            id: format!("radarr:{id}"),
            title: format!("file {id}"),
            kind: kind.into(),
            added_at: id,
        }
    }

    #[test]
    fn keeps_latest_metadata_and_initial_category_without_merging_other_entities() {
        let items = [
            item(1, "movie"),
            item(2, "movie"),
            item(3, "movie_upgrade"),
            item(4, "movie_upgrade"),
        ];
        let entities = BTreeMap::from([(1, (10, 0)), (2, (20, 0)), (3, (10, 0)), (4, (10, 0))]);
        let (result, originals) = coalesce(&items, &entities);
        assert_eq!(result, vec![item(2, "movie"), item(4, "movie")]);
        assert_eq!(originals[&4].len(), 3);
        let (later, _) = coalesce(&items[2..], &entities);
        assert_eq!(later, vec![item(4, "movie_upgrade")]);
    }

    #[test]
    fn unknown_identity_never_merges() {
        let items = [item(1, "movie"), item(2, "movie_upgrade")];
        assert_eq!(coalesce(&items, &BTreeMap::new()).0, items);
    }
}
