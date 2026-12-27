//! Exact owner-scoped video metadata read, independent of any persisted index.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Args {
    pub(super) section: u64,
    pub(super) rating_key: u64,
}

pub(super) fn parse(input: Value) -> Option<Args> {
    let args: Args = serde_json::from_value(input).ok()?;
    (args.section > 0 && args.rating_key > 0).then_some(args)
}

pub(super) fn schema(mut base: Value) -> Value {
    base["properties"]["ratingKey"] = json!({
        "type":"integer","minimum":1,
        "description":"Exact Plex movie, show, season or episode ratingKey for a live read. Supply only section and ratingKey; no index or filters."
    });
    base
}

fn project(raw: &Value, section: u64, id: u64, library_kind: &str) -> Result<Value, ApiError> {
    let container = &raw["MediaContainer"];
    let rows = container["Metadata"].as_array().ok_or_else(invalid)?;
    if rows.len() != 1 || container["size"] != 1 {
        return Err(invalid());
    }
    let row = &rows[0];
    let expected = id.to_string();
    let kind = row["type"].as_str().ok_or_else(invalid)?;
    if !matches!(
        (library_kind, kind),
        ("movie", "movie") | ("show", "show" | "season" | "episode")
    ) || media_id(row).as_deref() != Some(expected.as_str())
    {
        return Err(invalid());
    }
    // Require section evidence, and reject contradictory evidence at either level.
    let mut verified_section = false;
    for value in [
        container.get("librarySectionID"),
        row.get("librarySectionID"),
    ]
    .into_iter()
    .flatten()
    {
        if numeric_field(value) != Some(section) {
            return Err(invalid());
        }
        verified_section = true;
    }
    if !verified_section {
        return Err(invalid());
    }
    let mut flag = metadata::video_flag(row);
    let known = flag["watchStatus"] != "unknown";
    let mut movie = json!(metadata::Movie::project(row));
    movie["genres"] = json!(metadata::live_genres(row));
    flag["id"] = json!(expected);
    flag["type"] = json!(kind);
    flag["metadata"] = movie;
    flag["details"] = super::super::live_details::project(row);
    Ok(json!({
        "source":"plexCurrentItemMetadata","mode":"live","section":section,
        "items":[flag],"providerRequests":9,"flagsComplete":known,
        "availability":if known {"confirmedWithinObservedScope"} else {"inconclusive"},
        "itemIdentityVerified":true,"snapshotComplete":false,"snapshotAtomic":false,
        "metadataFilterCoverageComplete":false,"nextOffset":null,
        "statusOrigin":"plexProfileFlag","manualOriginKnown":false,
        "historyIndependent":true,"absenceProvesUnwatched":false,
        "establishesPlaybackEvent":false,"establishesCompletion":false,
        "establishesPreference":false,"readOnly":true,"persisted":false
    }))
}

pub(super) async fn read(
    reader: &Reader<'_>,
    section: u64,
    id: u64,
    library_kind: &str,
) -> Result<Value, ApiError> {
    let raw = reader
        .page(&format!("/library/metadata/{id}?includeGuids=1"))
        .await?;
    project(&raw, section, id, library_kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(row: Value) -> Value {
        json!({"MediaContainer":{"size":1,"librarySectionID":7,"Metadata":[row]}})
    }

    #[test]
    fn exact_live_arguments_exclude_index_filters_and_mutations() {
        assert!(parse(json!({"section":7,"ratingKey":12})).is_some());
        for args in [
            json!({"section":7,"ratingKey":0}),
            json!({"section":0,"ratingKey":12}),
            json!({"section":7,"ratingKey":"12"}),
            json!({"section":7,"ratingKey":12,"offset":0}),
            json!({"section":7,"ratingKey":12,"studio":"Marvel"}),
            json!({"section":7,"ratingKey":12,"restart":true}),
            json!({"section":7,"ratingKey":12,"profile":17}),
        ] {
            assert!(parse(args).is_none());
        }
    }

    #[test]
    fn live_counts_require_positive_identity_and_explicit_evidence() {
        for (count, expected) in [(json!(1), "watched"), (json!(0), "unwatched")] {
            let raw = item(json!({"ratingKey":"12","type":"movie","viewCount":count,
                "Media":[{"Part":[{"file":"/private/media"}]}]}));
            let report = project(&raw, 7, 12, "movie").unwrap();
            assert_eq!(report["items"][0]["watchStatus"], expected);
            assert_eq!(report["persisted"], false);
            assert_eq!(report["snapshotComplete"], false);
            assert_eq!(report["manualOriginKnown"], false);
            assert!(!report.to_string().contains("/private/media"));
            assert!(project(&raw, 8, 12, "movie").is_err());
            assert!(project(&raw, 7, 13, "movie").is_err());
        }
        for row in [
            json!({"ratingKey":12,"type":"movie"}),
            json!({"ratingKey":12,"type":"movie","viewCount":-1}),
        ] {
            let report = project(&item(row), 7, 12, "movie").unwrap();
            assert_eq!(report["items"][0]["watchStatus"], "unknown");
            assert_eq!(report["availability"], "inconclusive");
        }
        assert!(project(
            &item(json!({"ratingKey":12,"type":"episode"})),
            7,
            12,
            "movie"
        )
        .is_err());
        assert!(project(
            &item(json!({"ratingKey":12,"type":"movie","librarySectionID":8})),
            7,
            12,
            "movie"
        )
        .is_err());
    }
    #[test]
    fn exact_tv_status_uses_explicit_consistent_episode_counts() {
        for kind in ["show", "season"] {
            for (total, viewed, expected) in [
                (10, 0, "unwatched"),
                (10, 4, "partiallyWatched"),
                (10, 10, "watched"),
                (10, 11, "unknown"),
                (0, 0, "unknown"),
            ] {
                let row = item(json!({"ratingKey":12,"type":kind,
                    "leafCount":total,"viewedLeafCount":viewed,"viewCount":1}));
                let report = project(&row, 7, 12, "show").unwrap();
                assert_eq!(report["items"][0]["watchStatus"], expected);
                assert!(report["items"][0]["viewCount"].is_null());
                assert_eq!(report["establishesCompletion"], false);
            }
            let missing = item(json!({"ratingKey":12,"type":kind,"viewCount":1}));
            let report = project(&missing, 7, 12, "show").unwrap();
            assert_eq!(report["items"][0]["watchStatus"], "unknown");
        }
        let episode = item(json!({"ratingKey":12,"type":"episode","viewCount":1}));
        let report = project(&episode, 7, 12, "show").unwrap();
        assert_eq!(report["items"][0]["watchStatus"], "watched");
        assert!(project(&episode, 7, 12, "movie").is_err());
    }
}
