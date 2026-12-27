//! Resolve a missing parent through exact episode and show keys in separate passes.
use super::*;

fn positive(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|id| *id != 0)
}

/// Retain only the parent link, excluding episode genres and external IDs.
pub(super) fn project(row: &Value, id: u64) -> Option<Value> {
    let parent = positive(&row["grandparentRatingKey"])?;
    if parent == id || positive(&row["parentRatingKey"]) == Some(parent) {
        return None;
    }
    Some(json!({"id":id,"show":parent}))
}

/// Apply verified cache links only to transient Plex event projections.
pub(super) fn resolve(items: &mut [Value], combined: bool, cache: &MetadataCache) {
    for item in items {
        if item["kind"] != "episode" || (combined && item["source"] != "plex") {
            continue;
        }
        let episode = positive(&item["mediaId"]);
        let direct = positive(&item["parentLookupId"]);
        let cached = episode.and_then(|id| {
            let link = cache.entries.get(&format!("episode:{id}"))?;
            let parent = positive(&link["show"])?;
            (link["id"] == id && parent != id).then_some(parent)
        });
        if let Some(parent) = direct {
            if episode == direct || cached.is_some_and(|id| id != parent) {
                item["parentIdentityEvidence"] = json!("conflict");
                item["plexMetadataStatus"] = json!("conflictingExternalIdentity");
            } else {
                item["parentIdentityEvidence"] = json!("plexHistory");
            }
        } else if item["parentLookupId"].is_null() {
            if let Some(parent) = cached {
                item["parentLookupId"] = json!(parent);
                item["parentIdentityEvidence"] = json!("plexEpisodeMetadata");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_episode_required_and_season_or_episode_ids_cannot_become_show_ids() {
        let row = json!({"type":"episode","ratingKey":4,"parentRatingKey":7,
            "grandparentRatingKey":"9","Guid":[{"id":"tvdb://123"}]});
        let expected = json!({"id":4,"show":9});
        assert_eq!(project_row(&row, 4, "episode"), Some(expected));
        assert!(project_row(&row, 5, "episode").is_none());
        assert!(project_row(&row, 4, "show").is_none());
        for invalid in [json!(4), json!(7), json!(0), json!("9/other"), Value::Null] {
            let mut bad = row.clone();
            bad["grandparentRatingKey"] = invalid;
            assert!(project_row(&bad, 4, "episode").is_none());
        }
    }

    #[test]
    fn conflicting_or_non_plex_parent_is_never_used() {
        let mut stored = MetadataCache::default();
        let link = json!({"id":4,"show":9});
        stored.entries.insert("episode:4".into(), link);
        let mut items = [
            json!({"source":"plex","kind":"episode","mediaId":4,"parentLookupId":8}),
            json!({"source":"quven","kind":"episode","mediaId":4}),
            json!({"source":"plex","kind":"episode","mediaId":4,"parentLookupId":"bad"}),
        ];
        resolve(&mut items, true, &stored);
        assert_eq!(items[0]["parentIdentityEvidence"], "conflict");
        assert!(items[1]["parentLookupId"].is_null());
        assert!(lookup_candidates(&items, true, &stored).is_empty());
    }
}
