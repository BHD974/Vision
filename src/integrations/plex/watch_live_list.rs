//! Bounded live provider-filter evidence; never a complete reconciled snapshot.
use super::*;

const LIVE_PAGES: usize = 2;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Args {
    pub(super) section: u64,
    #[serde(default)]
    live_filter: Filter,
    #[serde(default)]
    offset: u64,
    studio: Option<String>,
    genre: Option<String>,
    collection: Option<String>,
    external_id: Option<String>,
}

pub(super) fn parse(input: Value) -> Option<Args> {
    let args: Args = serde_json::from_value(input).ok()?;
    if args.section == 0
        || args.offset > MAX_OFFSET
        || args
            .studio
            .as_ref()
            .is_some_and(|s| !metadata::valid_label(s, 128))
        || args
            .genre
            .as_ref()
            .is_some_and(|s| !metadata::valid_label(s, 80))
        || args
            .collection
            .as_ref()
            .is_some_and(|s| !metadata::valid_label(s, 128))
        || args
            .external_id
            .as_ref()
            .is_some_and(|s| !metadata::valid_external_id(s))
    {
        return None;
    }
    Some(args)
}

pub(super) fn schema() -> Value {
    json!({"type":"object","additionalProperties":false,"required":["section"],
    "properties":{
        "section":{"type":"integer","minimum":1,"description":"Exact Plex movie library"},
        "liveFilter":{"type":"string","enum":["all","watched","unwatched"],"default":"all",
            "description":"Live provider filter, two pages per call. Do not combine with ratingKey."},
        "offset":{"type":"integer","minimum":0,"maximum":MAX_OFFSET,
            "description":"Provider row offset; follow nextOffset even on empty matches."},
        "studio":{"type":"string","minLength":1,"maxLength":128},
        "genre":{"type":"string","minLength":1,"maxLength":80},
        "collection":{"type":"string","minLength":1,"maxLength":128},
        "externalId":{"type":"string","maxLength":87}
    }})
}

#[derive(Default)]
struct Batch {
    ids: BTreeSet<String>,
    items: Vec<Value>,
    total: Option<u64>,
    next: Option<u64>,
    missing_metadata: usize,
}

impl Batch {
    fn append(&mut self, raw: &Value, args: &Args, offset: u64) -> Result<(), ApiError> {
        let projected = project(raw, args.section, offset, args.live_filter)?;
        let total = projected["total"].as_u64().ok_or_else(invalid)?;
        if self.total.is_some_and(|previous| previous != total) {
            return Err(invalid());
        }
        self.total = Some(total);
        let rows = raw["MediaContainer"]["Metadata"]
            .as_array()
            .into_iter()
            .flatten();
        let items = projected["items"].as_array().ok_or_else(invalid)?;
        for (row, item) in rows.zip(items) {
            let id = item["id"].as_str().ok_or_else(invalid)?;
            if !self.ids.insert(id.to_owned()) {
                return Err(invalid());
            }
            let movie = metadata::Movie::project(row);
            let genres = metadata::live_genres(row);
            if !metadata::covered(
                Some(&movie),
                &args.studio,
                &args.collection,
                &args.external_id,
            ) || (args.genre.is_some() && genres.is_none())
            {
                self.missing_metadata += 1;
            }
            if metadata::matches(
                Some(&movie),
                &args.studio,
                &args.collection,
                &args.external_id,
            ) && metadata::genre_matches(genres.as_deref(), &args.genre)
            {
                let mut movie = json!(movie);
                movie["genres"] = json!(genres);
                let (status, evidence) = match args.live_filter {
                    Filter::Watched => ("watched", "providerFilterMembership"),
                    Filter::Unwatched => ("unwatched", "providerFilterMembership"),
                    Filter::All => match item["viewCount"].as_u64() {
                        Some(0) => ("unwatched", "explicitViewCount"),
                        Some(_) => ("watched", "explicitViewCount"),
                        None => ("unknown", "unknown"),
                    },
                };
                self.items.push(json!({
                    "id":id,"metadata":movie,"watchStatus":status,
                    "viewCount":item["viewCount"],"statusEvidence":evidence
                }));
            }
        }
        self.next = projected["nextOffset"].as_u64();
        Ok(())
    }

    fn result(self, args: &Args, requests: usize) -> Value {
        json!({
            "source":"plexCurrentFilter","mode":"liveFilter","section":args.section,
            "filter":args.live_filter,"offset":args.offset,"providerTotal":self.total,
            "providerRowsObserved":self.ids.len(),"pageRequests":requests,
            "items":self.items,"nextOffset":self.next,
            "metadataMissingObserved":self.missing_metadata,
            "metadataFilterCoverageComplete":false,
            "observedMetadataComplete":self.missing_metadata==0,
            "availability":"partialProviderFilterEvidence","snapshotComplete":false,
            "snapshotAtomic":false,"crossPartitionVerified":false,
            "paginationStable":false,"filterAbsenceProvesNonmembership":false,
            "absenceProvesUnwatched":false,"historyIndependent":true,
            "manualOriginKnown":false,"statusOrigin":"plexProfileFlag",
            "establishesPlaybackEvent":false,"establishesCompletion":false,
            "establishesPreference":false,"readOnly":true,"persisted":false
        })
    }
}

pub(super) async fn read(reader: &Reader<'_>, args: Args) -> Result<Value, ApiError> {
    let mut batch = Batch::default();
    let mut offset = args.offset;
    let mut requests = 0;
    for _ in 0..LIVE_PAGES {
        let raw = reader
            .page(&filter_path(args.section, offset, args.live_filter))
            .await?;
        batch.append(&raw, &args, offset)?;
        requests += 1;
        let Some(next) = batch.next else {
            break;
        };
        if next > MAX_OFFSET {
            return Err(invalid());
        }
        offset = next;
    }
    Ok(batch.result(&args, requests))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(offset: u64, total: u64, rows: Value) -> Value {
        json!({"MediaContainer":{
            "librarySectionID":7,"offset":offset,"totalSize":total,
            "size":rows.as_array().unwrap().len(),"Metadata":rows
        }})
    }

    #[test]
    fn live_filter_arguments_are_strict_and_do_not_grant_mutation() {
        assert!(parse(json!({"section":7,"liveFilter":"unwatched","offset":50})).is_some());
        assert!(parse(json!({"section":7,"liveFilter":"all"})).is_some());
        assert!(parse(json!({"section":7})).is_some());
        for input in [
            json!({"section":7,"liveFilter":"watched","genre":""}),
            json!({"section":7,"liveFilter":"watched","ratingKey":12}),
            json!({"section":7,"liveFilter":"watched","generation":"a".repeat(64)}),
            json!({"section":7,"liveFilter":"watched","profile":17}),
            json!({"section":7,"liveFilter":"watched","restart":true}),
            json!({"section":7,"liveFilter":"watched","offset":MAX_OFFSET+1}),
        ] {
            assert!(parse(input).is_none());
        }
    }

    #[test]
    fn genre_filter_combines_with_exact_collection_and_status() {
        let args = parse(json!({
            "section":7,"liveFilter":"unwatched","genre":"adventure","collection":"Fixture Saga"
        }))
        .unwrap();
        let raw = page(
            0,
            3,
            json!([
                {"ratingKey":1,"type":"movie","Genre":[{"tag":"Adventure"}],
                    "Collection":[{"tag":"Fixture Saga"}]},
                {"ratingKey":2,"type":"movie","Genre":[{"tag":"Animation"}],
                    "Collection":[{"tag":"Fixture Saga"}]},
                {"ratingKey":3,"type":"movie","title":"Adventure","Collection":[{"tag":"Fixture Saga"}]}
            ]),
        );
        let mut batch = Batch::default();
        batch.append(&raw, &args, 0).unwrap();
        assert_eq!(batch.items.len(), 1);
        assert_eq!(batch.items[0]["id"], "1");
        assert_eq!(batch.items[0]["metadata"]["genres"], json!(["Adventure"]));
        assert_eq!(batch.missing_metadata, 1);
    }

    #[test]
    fn live_filter_membership_is_partial_and_exact_metadata_only() {
        let args = parse(json!({
            "section":7,"liveFilter":"unwatched","studio":"Marvel Studios"
        }))
        .unwrap();
        let first = page(
            0,
            3,
            json!([{"ratingKey":"12","type":"movie","title":"Marvel in a title"}]),
        );
        let mut batch = Batch::default();
        batch.append(&first, &args, 0).unwrap();
        assert_eq!(batch.next, Some(1));
        assert!(batch.items.is_empty());
        assert_eq!(batch.missing_metadata, 1);
        let second = page(
            1,
            3,
            json!([{"ratingKey":"13","type":"movie","studio":"Marvel Studios",
                "Media":[{"Part":[{"file":"/private/media"}]}]}]),
        );
        batch.append(&second, &args, 1).unwrap();
        assert!(batch.append(&second, &args, 1).is_err());
        let report = batch.result(&args, 2);
        assert_eq!(report["items"][0]["id"], "13");
        assert_eq!(report["items"][0]["watchStatus"], "unwatched");
        assert_eq!(report["items"][0]["viewCount"], Value::Null);
        assert_eq!(report["nextOffset"], 2);
        assert_eq!(report["snapshotComplete"], false);
        assert_eq!(report["metadataFilterCoverageComplete"], false);
        assert!(!report.to_string().contains("/private/media"));
        let contradiction = page(
            0,
            1,
            json!([{"ratingKey":"12","type":"movie","viewCount":1}]),
        );
        assert!(Batch::default().append(&contradiction, &args, 0).is_err());
    }
}
