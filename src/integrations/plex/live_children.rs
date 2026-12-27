//! Verified Plex membership and natural hierarchy reads.
use super::*;

fn failure(code: StatusCode) -> ApiError {
    error(code, "Relation Plex non vérifiée")
}

fn malformed() -> ApiError {
    failure(StatusCode::UNPROCESSABLE_ENTITY)
}

fn conflict() -> ApiError {
    failure(StatusCode::CONFLICT)
}

fn member_mismatch(declared: Option<u64>, total: Option<u64>, observed: usize) -> ApiError {
    (
        StatusCode::FAILED_DEPENDENCY,
        Json(json!({
            "error":"Compteurs de collection Plex contradictoires",
            "memberCountEvidence":{"declaredMemberCount":declared,"providerTotal":total,"observedRows":observed}
        })),
    )
}

/// Copies only structured count evidence for a failed collection reconciliation.
pub(in crate::plex) fn mismatch_evidence(code: StatusCode, body: &Value) -> Option<Value> {
    if code != StatusCode::FAILED_DEPENDENCY {
        return None;
    }
    let evidence = body.get("memberCountEvidence")?;
    Some(json!({
        "declaredMemberCount":number(&evidence["declaredMemberCount"]),
        "providerTotal":number(&evidence["providerTotal"]),
        "observedRows":number(&evidence["observedRows"])
    }))
}

fn missing() -> ApiError {
    failure(StatusCode::PRECONDITION_FAILED)
}

fn check(value: Option<&Value>, expected: u64) -> Result<(), ApiError> {
    if value.is_some_and(|v| number(v) != Some(expected)) {
        return Err(conflict());
    }
    Ok(())
}

fn relation(
    container: &Value,
    row: &Value,
    parent: &str,
    id: u64,
    section: u64,
) -> Result<(), ApiError> {
    check(row.get("librarySectionID"), section)?;
    if number(&row["ratingKey"]) == Some(id) {
        return Err(conflict());
    }
    if parent == "collection" {
        section_for(container, row, Some(section)).ok_or_else(missing)?;
        if row["type"] == "collection" {
            return Err(conflict());
        }
        return Ok(());
    }
    let kind = row["type"].as_str().ok_or_else(malformed)?;
    if !matches!(
        (parent, kind),
        ("show", "season") | ("season", "episode") | ("artist", "album") | ("album", "track")
    ) {
        return Err(conflict());
    }
    check(row.get("parentRatingKey"), id)?;
    if row.get("parentRatingKey").is_none() && container.get("parentRatingKey").is_none() {
        return Err(missing());
    }
    Ok(())
}

/// Selects public catalogue membership or strictly scoped owner video flags.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChildMode {
    Catalogue,
    MovieCollection,
    TvHierarchy,
}

fn flags(rows: &[Value], mode: ChildMode, section: u64) -> Result<Value, ApiError> {
    let mut watched = 0;
    let mut unwatched = 0;
    let mut partial = 0;
    let mut items = Vec::new();
    for row in rows {
        if mode == ChildMode::MovieCollection && row["type"] != "movie" {
            return Err(conflict());
        }
        let mut flag = super::super::watch_status::metadata::video_flag(row);
        match flag["watchStatus"].as_str() {
            Some("watched") => watched += 1,
            Some("unwatched") => unwatched += 1,
            Some("partiallyWatched") => partial += 1,
            _ => {}
        }
        if row.get("viewCount").is_some_and(|v| number(v).is_none()) {
            return Err(malformed());
        }
        let mut projected = item(row, Some(section), false).ok_or_else(malformed)?;
        flag["id"] = projected["ratingKey"].clone();
        if let Some(fields) = flag.as_object_mut() {
            for (key, value) in fields.iter_mut() {
                projected[key] = value.take();
            }
        }
        items.push(projected);
    }
    let known = watched + unwatched + partial;
    let unknown = rows.len() - known;
    Ok(
        json!({"items":items,"known":known,"watched":watched,"unwatched":unwatched,
        "partiallyWatched":partial,"unknown":unknown,"historyIndependent":true,
        "manualOriginKnown":false,"statusOrigin":"plexProfileFlag","absenceProvesUnwatched":false,
        "establishesPlaybackEvent":false,"establishesCompletion":false,"establishesPreference":false}),
    )
}

/// Reads an exact parent and at most two pages from its fixed children endpoint.
pub(crate) async fn read(
    reader: &Reader<'_>,
    section: u64,
    id: u64,
    start: u64,
    limit: u64,
    mode: ChildMode,
) -> Result<Value, ApiError> {
    let raw = reader
        .page(&format!("/library/metadata/{id}?includeGuids=1"))
        .await?;
    let c = &raw["MediaContainer"];
    let [parent] = c["Metadata"].as_array().ok_or_else(malformed)?.as_slice() else {
        return Err(malformed());
    };
    if c["size"] != 1 || number(&parent["ratingKey"]) != Some(id) {
        return Err(conflict());
    }
    check(c.get("librarySectionID"), section)?;
    check(parent.get("librarySectionID"), section)?;
    section_for(c, parent, Some(section)).ok_or_else(missing)?;
    let kind = parent["type"].as_str().ok_or_else(malformed)?;
    let allowed = match mode {
        ChildMode::Catalogue => {
            matches!(kind, "collection" | "show" | "season" | "artist" | "album")
        }
        ChildMode::MovieCollection => kind == "collection",
        ChildMode::TvHierarchy => matches!(kind, "show" | "season"),
    };
    if !allowed {
        return Err(conflict());
    }
    let declared = if kind == "collection" {
        parent
            .get("childCount")
            .map(|v| number(v).ok_or_else(malformed))
            .transpose()?
    } else {
        None
    };
    let mut offset = start;
    let mut rows = Vec::new();
    let mut ids = BTreeSet::new();
    let mut total = None;
    let mut pages = 0_u64;
    let mut more = false;
    for _ in 0..limit {
        let path = format!(
            "/library/metadata/{id}/children?excludeAllLeaves=1&includeGuids=1&X-Plex-Container-Start={offset}&X-Plex-Container-Size={PAGE}"
        );
        let raw = reader.page(&path).await?;
        let c = &raw["MediaContainer"];
        check(c.get("librarySectionID"), section)
            .map_err(|_| failure(StatusCode::MISDIRECTED_REQUEST))?;
        check(c.get("parentRatingKey"), id)?;
        check(c.get("ratingKey"), id)?;
        check(c.get("offset"), offset).map_err(|_| failure(StatusCode::RANGE_NOT_SATISFIABLE))?;
        if offset > 0 && c.get("offset").is_none() {
            return Err(missing());
        }
        let page = match c["Metadata"].as_array() {
            Some(data) => data.as_slice(),
            None if c["size"] == 0 && c.get("Metadata").is_none() => &[],
            None if c["size"] == 0 && declared == Some(0) && c["Metadata"].is_null() => &[],
            None => return Err(malformed()),
        };
        let size = page.len() as u64;
        let end = offset + size;
        let count = c
            .get("totalSize")
            .map(|v| number(v).ok_or_else(malformed))
            .transpose()?;
        if size <= PAGE
            && c["size"].as_u64() == Some(size)
            && declared.is_some_and(|n| count.is_some_and(|t| t != n))
        {
            return Err(member_mismatch(declared, count, rows.len() + page.len()));
        }
        if size > PAGE
            || c["size"].as_u64() != Some(size)
            || count
                .or(declared)
                .is_some_and(|n| end > n || (size == 0 && end != n))
            || (pages > 0 && total != count)
        {
            return Err(malformed());
        }
        total = count;
        for row in page {
            relation(c, row, kind, id, section)?;
            if !ids.insert(media_id(row).ok_or_else(malformed)?) {
                return Err(conflict());
            }
            rows.push(row.clone());
        }
        pages += 1;
        offset = end;
        more = total.or(declared).map_or(size == PAGE, |n| end < n);
        if !more || offset > MAX_OFFSET {
            break;
        }
    }
    if declared.is_some_and(|n| n < offset || total.is_some_and(|t| t != n)) {
        return Err(member_mismatch(declared, total, rows.len()));
    }
    let complete = start == 0 && !more && total.or(declared) == Some(offset);
    let personal = mode != ChildMode::Catalogue;
    let mut result = if personal {
        flags(&rows, mode, section)?
    } else {
        let items = rows
            .iter()
            .map(|row| item(row, Some(section), false).ok_or_else(malformed))
            .collect::<Result<Vec<_>, _>>()?;
        json!({"items":items})
    };
    result["source"] = json!("plexLive");
    result["availability"] = json!("available");
    result["section"] = json!(section);
    result["parentRatingKey"] = json!(id);
    result["parentType"] = json!(kind);
    result["offset"] = json!(start);
    result["total"] = json!(total.or(declared));
    result["observed"] = json!(rows.len());
    result["membersComplete"] = json!(complete);
    result["emptyMembersVerified"] = json!(complete && rows.is_empty());
    result["nextOffset"] = json!((more && offset <= MAX_OFFSET).then_some(offset));
    result["pageLimitReached"] = json!(more && offset > MAX_OFFSET);
    // Accounts, four credential probes, two identity checks and one section listing.
    result["providerRequests"] = json!(pages + 1 + if personal { 8 } else { 0 });
    result["readOnly"] = json!(true);
    result["persisted"] = json!(false);
    result["snapshotAtomic"] = json!(false);
    result["absenceProvesMissing"] = json!(false);
    if personal {
        result["flagsComplete"] = json!(complete && result["unknown"] == 0);
        result["snapshotComplete"] = json!(false);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn membership_is_not_a_natural_parent_link() {
        let c = json!({"librarySectionID":7});
        let mut row = json!({"ratingKey":21,"type":"episode","parentRatingKey":11});
        assert!(relation(&c, &row, "collection", 10, 7).is_ok());
        assert!(relation(&c, &row, "season", 10, 7).is_err());
        assert!(relation(&c, &row, "season", 11, 7).is_ok());
        row["librarySectionID"] = json!(8);
        assert!(relation(&c, &row, "collection", 10, 7).is_err());
        assert!(relation(&c, &row, "season", 11, 7).is_err());
    }

    #[test]
    fn natural_children_require_matching_types_and_parent_evidence() {
        let c = json!({"parentRatingKey":10});
        let album = json!({"type":"album","ratingKey":20});
        assert!(relation(&c, &album, "artist", 10, 7).is_ok());
        assert!(relation(&c, &album, "album", 10, 7).is_err());
        assert!(relation(&Value::Null, &album, "artist", 10, 7).is_err());
        let track = json!({"type":"track","ratingKey":30,"parentRatingKey":20});
        assert!(relation(&Value::Null, &track, "album", 20, 7).is_ok());
    }
}
