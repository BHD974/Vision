use super::RecentItem;
use std::collections::BTreeMap;

fn episode(item: &RecentItem) -> Option<(&str, u64)> {
    if !item.id.starts_with("sonarr:") {
        return None;
    }
    let (prefix, rest) = item.title.split_once("\n𝐄́𝐩𝐢𝐬𝐨𝐝𝐞 : ")?;
    let line = rest.lines().next()?;
    Some((prefix, line.parse().ok()?))
}

fn same_season(a: &RecentItem, b: &RecentItem) -> bool {
    a.kind == b.kind && matches!((episode(a), episode(b)), (Some((a, _)), Some((b, _))) if a == b)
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
            while end < items.len() && end - offset < size && episode(&items[end]).is_none() {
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
    let (_, rest) = first.title.split_once("\n𝐄́𝐩𝐢𝐬𝐨𝐝𝐞 : ")?;
    let (_, suffix) = rest.split_once('\n').unwrap_or((rest, ""));
    Some(format!("{prefix}\n𝐄́𝐩𝐢𝐬𝐨𝐝𝐞 : {}\n{suffix}", ranges(numbers)))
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
    fn ranges_preserve_gaps_and_remove_duplicates() {
        assert_eq!(ranges(vec![10, 6, 8, 9, 8]), "06, 08-10");
        assert_eq!(ranges(vec![6, 7, 8, 9, 10]), "06-10");
    }
}
