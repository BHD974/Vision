//! Bounded multi-ID metadata read; rejects incomplete or foreign responses.
use super::*;

pub(in crate::plex) const MAX_KEYS: usize = 10;

pub(super) fn valid(keys: &[u64]) -> bool {
    !keys.is_empty()
        && keys.len() <= MAX_KEYS
        && keys.iter().all(|id| *id > 0)
        && keys.iter().collect::<BTreeSet<_>>().len() == keys.len()
}

pub(super) fn path(keys: &[u64]) -> String {
    let ids = keys
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(",");
    format!("/library/metadata/{ids}?includeGuids=1")
}

fn project(raw: &Value, section: u64, keys: &[u64]) -> Option<Value> {
    let c = raw.get("MediaContainer")?;
    let rows = c["Metadata"].as_array()?;
    let count = keys.len() as u64;
    if rows.len() != keys.len()
        || number(&c["size"]) != Some(count)
        || c.get("totalSize").is_some_and(|v| number(v) != Some(count))
        || c.get("offset").is_some_and(|v| number(v) != Some(0))
    {
        return None;
    }
    let mut seen = BTreeSet::new();
    let mut items = Vec::new();
    for row in rows {
        let id = number(&row["ratingKey"])?;
        if !keys.contains(&id) || !seen.insert(id) {
            return None;
        }
        let section = section_for(c, row, Some(section))?;
        items.push(item(row, section, true)?);
    }
    Some(
        json!({"source":"plexLive","availability":"available","section":section,
        "items":items,"requested":count,"observed":items.len(),"membersComplete":true,
        "providerRequests":1,"readOnly":true,"persisted":false,"snapshotAtomic":false,
        "absenceProvesMissing":false,"technicalCompletenessEstablished":false}),
    )
}

pub(in crate::plex) async fn read(
    reader: &Reader<'_>,
    section: u64,
    keys: &[u64],
) -> Result<Value, ApiError> {
    let raw = reader.page(&path(keys)).await?;
    project(&raw, section, keys).ok_or_else(|| {
        error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Métadonnées groupées Plex non vérifiées",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_requires_exact_unique_ids_and_section_and_redacts_flags() {
        let raw = json!({"MediaContainer":{"size":2,"librarySectionID":7,
            "Metadata":[{"ratingKey":2,"type":"movie","viewCount":2,"Media":[{"Part":[{"file":"/private"}]}]},
            {"ratingKey":1,"type":"movie","lastViewedAt":1}]}});
        let report = project(&raw, 7, &[1, 2]).unwrap();
        assert_eq!(report["observed"], 2);
        assert_eq!(report["membersComplete"], true);
        assert!(!report.to_string().contains("viewCount"));
        assert!(!report.to_string().contains("lastViewedAt"));
        assert!(!report.to_string().contains("/private"));
        assert!(project(&raw, 7, &[1, 3]).is_none());
        assert!(project(&raw, 8, &[1, 2]).is_none());
        assert!(!valid(&[1, 1]));
        assert!(!valid(&[0]));
        assert!(!valid(&(1..=11).collect::<Vec<_>>()));
        assert_eq!(path(&[1, 2]), "/library/metadata/1,2?includeGuids=1");
    }
}
