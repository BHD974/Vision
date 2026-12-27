//! Bounded owner-scoped TV inventory, with exact genre evidence per live row.
use super::*;
use crate::plex::live_catalogue::batch as details;

const MAX_GENRES: usize = 8;
const PAGES: u64 = 2;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Args {
    pub(super) section: u64,
    series_inventory: bool,
    #[serde(default)]
    offset: u64,
    #[serde(default)]
    genres: Vec<String>,
    #[serde(default)]
    genre_details: bool,
}

pub(super) fn parse(input: Value) -> Option<Args> {
    let args: Args = serde_json::from_value(input).ok()?;
    let unique: BTreeSet<_> = args.genres.iter().map(String::as_str).collect();
    (args.series_inventory
        && args.section > 0
        && args.offset <= MAX_OFFSET
        && args.genres.len() <= MAX_GENRES
        && args.genres.len() == unique.len()
        && args.genres.iter().all(|s| metadata::valid_genre_query(s)))
    .then_some(args)
}

impl Args {
    fn page_size(&self) -> u64 {
        if self.genre_details {
            details::MAX_KEYS as u64
        } else {
            PAGE
        }
    }

    fn genre_match(&self, tags: &Value) -> Option<bool> {
        if self.genres.is_empty() {
            return Some(true);
        }
        tags.as_array().map(|tags| {
            self.genres.iter().any(|query| {
                let key = metadata::genre_key(query);
                tags.iter()
                    .filter_map(Value::as_str)
                    .any(|tag| metadata::genre_key(tag) == key)
            })
        })
    }
}

#[derive(Default)]
struct Batch {
    ids: BTreeSet<String>,
    items: Vec<Value>,
    total: Option<u64>,
    next: Option<u64>,
    unknown_flags: usize,
}

impl Batch {
    fn append(&mut self, raw: &Value, args: &Args, offset: u64) -> Result<(), ApiError> {
        let c = &raw["MediaContainer"];
        let rows = match c["Metadata"].as_array() {
            Some(rows) => rows.as_slice(),
            None if c["size"] == 0 && c["Metadata"].is_null() => &[],
            None => return Err(invalid()),
        };
        let size = rows.len() as u64;
        let total = numeric_field(&c["totalSize"]).ok_or_else(invalid)?;
        let end = offset.checked_add(size).ok_or_else(invalid)?;
        if size > args.page_size()
            || numeric_field(&c["size"]) != Some(size)
            || numeric_field(&c["offset"]) != Some(offset)
            || numeric_field(&c["librarySectionID"]) != Some(args.section)
            || end > total
            || (size == 0 && end < total)
            || self.total.is_some_and(|n| n != total)
        {
            return Err(invalid());
        }
        self.total = Some(total);
        for row in rows {
            let id = media_id(row).ok_or_else(invalid)?;
            if row["type"] != "show"
                || row
                    .get("librarySectionID")
                    .is_some_and(|v| numeric_field(v) != Some(args.section))
                || !self.ids.insert(id.clone())
            {
                return Err(invalid());
            }
            let genres = json!(metadata::live_genres(row));
            let genre_match = args.genre_match(&genres);
            let mut item = metadata::video_flag(row);
            self.unknown_flags += usize::from(item["watchStatus"] == "unknown");
            item["id"] = json!(id);
            item["type"] = json!("show");
            item["metadata"] = json!(metadata::Movie::project(row));
            item["metadata"]["genres"] = genres;
            item["animationEvidence"] = super::super::live_details::animation(row);
            item["genreSource"] = json!("plexInventory");
            item["genreMatch"] = json!(genre_match);
            self.items.push(item);
        }
        self.next = (end < total).then_some(end);
        Ok(())
    }

    async fn enrich(
        &mut self,
        reader: &Reader<'_>,
        args: &Args,
        start: usize,
    ) -> Result<bool, ApiError> {
        let rows = &mut self.items[start..];
        if rows.is_empty() {
            return Ok(false);
        }
        let keys = rows
            .iter()
            .map(|row| numeric_field(&row["id"]).ok_or_else(invalid))
            .collect::<Result<Vec<_>, _>>()?;
        let report = details::read(reader, args.section, &keys).await?;
        let exact = report["items"].as_array().ok_or_else(invalid)?;
        for row in rows {
            let item = exact
                .iter()
                .find(|item| item["ratingKey"] == row["id"] && item["type"] == "show")
                .ok_or_else(invalid)?;
            row["inventoryGenres"] = row["metadata"]["genres"].clone();
            row["metadata"]["genres"] = item["genres"].clone();
            row["genreMatch"] = json!(args.genre_match(&item["genres"]));
            row["genreSource"] = json!("plexExactMetadata");
            row["animationEvidence"] = item["details"]["animationEvidence"].clone();
        }
        Ok(true)
    }

    fn result(self, args: &Args, requests: u64) -> Value {
        let complete = args.offset == 0 && self.next.is_none();
        let missing_genres = self
            .items
            .iter()
            .filter(|row| row["metadata"]["genres"].is_null())
            .count();
        json!({"source":"plexCurrentSeriesInventory","availability":"available",
            "section":args.section,"items":self.items,"offset":args.offset,
            "providerTotal":self.total,"providerRowsObserved":self.ids.len(),
            "nextOffset":self.next.filter(|n| *n <= MAX_OFFSET),
            "pageLimitReached":self.next.is_some_and(|n| n > MAX_OFFSET),
            "membersComplete":complete,"flagsComplete":complete && self.unknown_flags==0,
            "unknownFlagsObserved":self.unknown_flags,"genreMetadataMissingObserved":missing_genres,
            "genreMatchMode":"normalizedAnyObservedTag","genreMatchScope":if args.genre_details {"exactMetadata"} else {"inventoryOnly"},
            "genreDetails":args.genre_details,"genreAbsenceConclusive":false,
            "metadataFilterCoverageComplete":complete && args.genre_details && missing_genres==0,
            "genres":args.genres,"providerRequests":requests+8,
            "historyIndependent":true,"statusOrigin":"plexProfileFlag","manualOriginKnown":false,
            "establishesPlaybackEvent":false,"establishesCompletion":false,"establishesPreference":false,
            "absenceProvesUnwatched":false,"snapshotAtomic":false,"snapshotComplete":false,
            "persisted":false,"readOnly":true})
    }
}

pub(super) async fn read(reader: &Reader<'_>, args: Args) -> Result<Value, ApiError> {
    let mut batch = Batch::default();
    let mut offset = args.offset;
    let mut requests = 0;
    for _ in 0..PAGES {
        let path = format!(
            "/library/sections/{}/all?type=2&includeGuids=1&X-Plex-Container-Start={offset}&X-Plex-Container-Size={}",
            args.section, args.page_size()
        );
        let raw = reader.page(&path).await?;
        let start = batch.items.len();
        batch.append(&raw, &args, offset)?;
        requests += 1;
        if args.genre_details && batch.enrich(reader, &args, start).await? {
            requests += 1;
        }
        let Some(next) = batch.next else {
            break;
        };
        if next > MAX_OFFSET {
            break;
        }
        offset = next;
    }
    Ok(batch.result(&args, requests))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn series_pages_preserve_unknown_genres_and_flags() {
        let args = parse(json!({"section":8,"seriesInventory":true,"genres":["Isekai","Fantasy"]}))
            .unwrap();
        let data = json!({"MediaContainer":{"size":3,"offset":0,"totalSize":3,"librarySectionID":8,
        "Metadata":[
            {"type":"show","ratingKey":21,"leafCount":10,"viewedLeafCount":4,"Genre":[{"tag":"Isekaï"}]},
            {"type":"show","ratingKey":22,"leafCount":10,"viewedLeafCount":10,"Genre":[{"tag":"Drama"}]},
            {"type":"show","ratingKey":23,"leafCount":10,"file":"/private/path"}
        ]}});
        let mut batch = Batch::default();
        batch.append(&data, &args, 0).unwrap();
        let report = batch.result(&args, 1);
        assert_eq!(report["items"][0]["watchStatus"], "partiallyWatched");
        assert_eq!(report["items"][0]["genreMatch"], true);
        assert_eq!(report["items"][0]["metadata"]["genres"][0], "Isekaï");
        assert_eq!(report["items"][0]["statusEvidence"], "leafCounts");
        assert_eq!(report["items"][2]["statusEvidence"], "insufficient");
        assert_eq!(report["items"][1]["genreMatch"], false);
        assert!(report["items"][2]["genreMatch"].is_null());
        assert_eq!(report["items"][2]["watchStatus"], "unknown");
        assert_eq!(report["membersComplete"], true);
        assert_eq!(report["flagsComplete"], false);
        assert_eq!(report["metadataFilterCoverageComplete"], false);
        assert!(!report.to_string().contains("/private/path"));
    }

    #[test]
    fn accepts_eight_distinct_labels_including_normalized_aliases() {
        let args = parse(json!({"section":8,"seriesInventory":true,"genres":
            ["Isekai","Isekaï","Fantastique","Fantasy","Ecchi","VRMMO","Animation","Manga"]}))
        .unwrap();
        assert_eq!(args.genre_match(&json!(["Isekaï"])), Some(true));
        assert_eq!(args.genre_match(&json!(["Drama"])), Some(false));
        assert_eq!(args.genre_match(&Value::Null), None);
        assert!(parse(json!({"section":8,"seriesInventory":true,"genres":["Isekaï"]})).is_some());
        assert_eq!(args.page_size(), PAGE);
        let exact = parse(json!({"section":8,"seriesInventory":true,"genreDetails":true})).unwrap();
        assert_eq!(exact.page_size(), details::MAX_KEYS as u64);
    }

    #[test]
    fn rejects_conflicts_and_unbounded_or_mixed_arguments() {
        for args in [
            json!({"section":8,"seriesInventory":false}),
            json!({"section":8,"seriesInventory":true,"ratingKey":21}),
            json!({"section":8,"seriesInventory":true,"genres":["Isekai","Isekai"]}),
            json!({"section":8,"seriesInventory":true,"genres":["a","b","c","d","e","f","g","h","i"]}),
            json!({"section":8,"seriesInventory":true,"genres":["bad\nlabel"]}),
            json!({"section":8,"seriesInventory":true,"offset":MAX_OFFSET+1}),
        ] {
            assert!(parse(args).is_none());
        }
        let args = parse(json!({"section":8,"seriesInventory":true})).unwrap();
        let data = json!({"MediaContainer":{"size":1,"offset":0,"totalSize":1,"librarySectionID":8,
            "Metadata":[{"ratingKey":21,"type":"movie"}]}});
        assert!(Batch::default().append(&data, &args, 0).is_err());
    }
}
