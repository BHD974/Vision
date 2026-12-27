use super::RecentItem;
use std::collections::BTreeMap;

fn episode_parts(title: &str) -> Option<(&str, &str)> {
    for label in ["𝐄́𝐩𝐢𝐬𝐨𝐝𝐞", "Episode", "Episodio"] {
        if let Some(parts) = title.split_once(&format!("\n{label} : ")) {
            return Some(parts);
        }
    }
    None
}

fn episode(item: &RecentItem) -> Option<(&str, u64)> {
    if !item.id.starts_with("sonarr:") {
        return None;
    }
    let (prefix, rest) = episode_parts(&item.title)?;
    let line = rest.lines().next()?;
    Some((prefix, line.parse().ok()?))
}

fn same_season(a: &RecentItem, b: &RecentItem) -> bool {
    let suffix = |item: &RecentItem| {
        episode_parts(&item.title)
            .and_then(|(_, rest)| rest.split_once('\n'))
            .map(|(_, tail)| tail.to_owned())
            .unwrap_or_default()
    };
    a.kind == b.kind
        && matches!((episode(a), episode(b)), (Some((a, _)), Some((b, _))) if a == b)
        && suffix(a) == suffix(b)
}

// Keep chronological order so advancing the history cursor cannot skip imports.
pub(super) fn batches(
    items: &[RecentItem],
    size: usize,
    series_ids: &BTreeMap<u64, u64>,
) -> Vec<Vec<RecentItem>> {
    let mut result = Vec::new();
    let mut offset = 0;
    while offset < items.len() {
        let first = &items[offset];
        let mut end = offset + 1;
        if episode(first).is_some() {
            while end < items.len()
                && end - offset < 20
                && series_ids
                    .get(&first.added_at)
                    .is_some_and(|id| series_ids.get(&items[end].added_at) == Some(id))
                && same_season(first, &items[end])
            {
                end += 1;
            }
        } else {
            while end < items.len()
                && end - offset < size
                && episode(&items[end]).is_none()
                && first.kind == items[end].kind
            {
                end += 1;
            }
        }
        result.push(items[offset..end].to_vec());
        offset = end;
    }
    result
}

fn ranges(mut numbers: Vec<u64>) -> String {
    numbers.sort_unstable();
    numbers.dedup();
    let mut result = Vec::new();
    let mut iter = numbers.into_iter().peekable();
    while let Some(start) = iter.next() {
        let mut end = start;
        while iter
            .peek()
            .is_some_and(|next| end.checked_add(1) == Some(*next))
        {
            end = iter.next().unwrap_or(end);
        }
        result.push(if start == end {
            format!("{start:02}")
        } else {
            format!("{start:02}-{end:02}")
        });
    }
    result.join(", ")
}

pub(super) fn combined(items: &[RecentItem]) -> Option<String> {
    let first = items.first()?;
    let (prefix, _) = episode(first)?;
    if !items.iter().all(|item| same_season(first, item)) {
        return None;
    }
    let numbers = items
        .iter()
        .filter_map(|item| episode(item).map(|(_, n)| n))
        .collect();
    let (_, rest) = episode_parts(&first.title)?;
    let (_, suffix) = rest.split_once('\n').unwrap_or((rest, ""));
    let label = first.title[prefix.len()..].split_once(" : ")?.0;
    Some(format!("{prefix}{label} : {}\n{suffix}", ranges(numbers)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_titles_from_distinct_series_are_not_combined() {
        let items: Vec<_> = (1..=3)
            .map(|id| RecentItem {
                id: format!("sonarr:{id}"),
                title: format!("Series\n𝐒𝐚𝐢𝐬𝐨𝐧 : 1\n𝐄́𝐩𝐢𝐬𝐨𝐝𝐞 : {id:02}"),
                kind: "episode_import".into(),
                added_at: id,
            })
            .collect();
        let ids = BTreeMap::from([(1, 10), (2, 10), (3, 11)]);
        let groups = batches(&items, 1, &ids);
        assert_eq!(groups.iter().map(Vec::len).collect::<Vec<_>>(), vec![2, 1]);
        assert!(combined(&groups[0]).unwrap().contains("01-02"));
        assert_eq!(batches(&items, 1, &BTreeMap::new()).len(), 3);
    }

    #[test]
    fn localized_episode_labels_preserve_grouping_and_artwork() {
        for language in ["fr", "en", "es", "it", "de"] {
            let label = crate::i18n::translate(language, "notification.field.episode");
            let items: Vec<_> = (6..=10)
                .map(|id| RecentItem {
                    id: format!("sonarr:{id}"),
                    title: format!(
                        "Series\nSeason : 1\n{label} : {id:02}\n![Poster](https://image.tmdb.org/a.jpg)"
                    ),
                    kind: "episode_import".into(),
                    added_at: id,
                })
                .collect();
            let ids = (6..=10).map(|id| (id, 42)).collect();
            let groups = batches(&items, 1, &ids);
            assert_eq!(groups.len(), 1, "{language}");
            let body = combined(&groups[0]).unwrap();
            assert!(body.contains(&format!("{label} : 06-10")), "{language}");
            assert!(body.contains("![Poster](https://image.tmdb.org/a.jpg)"));
        }
    }

    #[test]
    fn different_notification_kinds_keep_independent_priorities() {
        let items: Vec<_> = ["movie", "music_album", "movie"]
            .into_iter()
            .enumerate()
            .map(|(index, kind)| RecentItem {
                id: format!("example:{index}"),
                title: "Example".into(),
                kind: kind.into(),
                added_at: index as u64,
            })
            .collect();
        let groups = batches(&items, 10, &BTreeMap::new());
        assert_eq!(
            groups.iter().map(Vec::len).collect::<Vec<_>>(),
            vec![1, 1, 1]
        );
    }

    #[test]
    fn different_technical_suffixes_are_not_combined() {
        let items: Vec<_> = ["AV1", "H264"]
            .into_iter()
            .enumerate()
            .map(|(index, codec)| RecentItem {
                id: format!("sonarr:{}", index + 1),
                title: format!(
                    "Example\nSeason : 1\nEpisode : {}\nCodec : {codec}",
                    index + 1
                ),
                kind: "episode".into(),
                added_at: index as u64 + 1,
            })
            .collect();
        assert!(combined(&items).is_none());
        assert_eq!(
            batches(&items, 20, &BTreeMap::from([(1, 1), (2, 1)])).len(),
            2
        );
    }

    #[test]
    fn ranges_preserve_gaps_and_remove_duplicates() {
        assert_eq!(ranges(vec![10, 6, 8, 9, 8]), "06, 08-10");
        assert_eq!(ranges(vec![6, 7, 8, 9, 10]), "06-10");
    }
}
