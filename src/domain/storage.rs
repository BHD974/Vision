use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

/// A conservative classification of video codecs reported by media services.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Codec {
    Av1,
    H264,
    H265,
    Other,
    Unknown,
}

/// A storage breakdown that never treats an incomplete size sum as a total.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Inventory {
    pub(crate) file_count: usize,
    pub(crate) known_file_count: usize,
    pub(crate) known_bytes: Option<u64>,
    pub(crate) complete_bytes: Option<u64>,
    pub(crate) duplicate_count: usize,
    pub(crate) invalid_identity_count: usize,
    pub(crate) codecs: BTreeMap<Codec, usize>,
    pub(crate) resolutions: BTreeMap<String, usize>,
    pub(crate) libraries: BTreeMap<String, LibraryInventory>,
    pub(crate) largest: Vec<LargeFile>,
}

/// Large files are observations, not recommended transcodes or proven savings.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LargeFile {
    pub(crate) id: u64,
    pub(crate) title: Option<String>,
    pub(crate) size: u64,
    pub(crate) codec: Codec,
    pub(crate) resolution: String,
    pub(crate) av1_review: bool,
    pub(crate) savings_bytes: Option<u64>,
}

/// A per-library logical size subtotal, distinct from NAS physical occupancy.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LibraryInventory {
    pub(crate) file_count: usize,
    pub(crate) known_file_count: usize,
    pub(crate) known_bytes: Option<u64>,
    pub(crate) complete_bytes: Option<u64>,
}

fn codec(value: Option<&str>) -> Codec {
    let normalized: String = value
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    match normalized.as_str() {
        "av1" | "av01" => Codec::Av1,
        "h264" | "x264" | "avc" => Codec::H264,
        "h265" | "x265" | "hevc" => Codec::H265,
        "" | "unknown" => Codec::Unknown,
        _ => Codec::Other,
    }
}

fn resolution(value: Option<&str>) -> String {
    let value = value.unwrap_or_default().to_ascii_lowercase();
    if value.contains("2160") || value == "4k" || value == "uhd" {
        "2160p".into()
    } else if value.contains("1080") {
        "1080p".into()
    } else if value.contains("720") {
        "720p".into()
    } else if value.contains("480") {
        "480p".into()
    } else {
        "inconnue".into()
    }
}

/// Summarizes a sanitized Sonarr file inventory using unique file IDs.
pub(crate) fn sonarr_inventory(files: &[Value]) -> Inventory {
    let normalized: Vec<Value> = files
        .iter()
        .map(|file| {
            serde_json::json!({
                "id": file.get("id"),
                "hasFile": true,
                "size": file.get("size"),
                "quality": file.get("quality"),
                "rootFolderPath": file.get("rootFolderPath"),
                "videoCodec": file.pointer("/mediaInfo/videoCodec")
            })
        })
        .collect();
    radarr_inventory(&normalized)
}

/// Summarizes a sanitized Radarr catalog without guessing missing sizes.
pub(crate) fn radarr_inventory(movies: &[Value]) -> Inventory {
    summarize(movies)
}

fn summarize(movies: &[Value]) -> Inventory {
    let mut acc = Accumulator::new();
    for movie in movies
        .iter()
        .filter(|m| m.get("hasFile").and_then(Value::as_bool) == Some(true))
    {
        acc.add(movie);
    }
    acc.finish()
}

#[path = "storage_accumulator.rs"]
mod accumulator;
use accumulator::Accumulator;
pub(crate) use accumulator::SonarrAccumulator;

#[cfg(test)]
fn sonarr_global_inventory(series: &[Value], files: &[Value], roots: &[String]) -> Inventory {
    let mut acc = SonarrAccumulator::new(series, roots);
    for file in files {
        acc.add(file);
    }
    acc.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn complete_radarr_inventory_deduplicates_identity_without_double_counting() {
        let items = vec![
            json!({"id":1,"hasFile":true,"size":200,"videoCodec":"HEVC","quality":"Bluray-2160p"}),
            json!({"id":1,"hasFile":true,"size":200}),
            json!({"id":2,"hasFile":true,"size":100,"videoCodec":"AV1","quality":"WEB-1080p"}),
            json!({"id":3,"hasFile":false,"size":5000}),
        ];
        let result = radarr_inventory(&items);
        assert_eq!(result.file_count, 2);
        assert_eq!(result.known_bytes, Some(300));
        assert_eq!(result.complete_bytes, None);
        assert_eq!(result.duplicate_count, 1);
        assert_eq!(result.codecs[&Codec::H265], 1);
        assert_eq!(result.resolutions["1080p"], 1);
    }

    #[test]
    fn unknown_sizes_never_turn_partial_totals_into_complete_totals() {
        let result = radarr_inventory(&[
            json!({"id":1,"hasFile":true,"size":300}),
            json!({"id":2,"hasFile":true,"size":null}),
        ]);
        assert_eq!(result.known_bytes, Some(300));
        assert_eq!(result.known_file_count, 1);
        assert_eq!(result.complete_bytes, None);
    }

    #[test]
    fn verified_complete_total_requires_all_sizes_and_stable_identities() {
        let result = radarr_inventory(&[json!({"id":8,"hasFile":true,"size":0})]);
        assert_eq!(result.complete_bytes, Some(0));
        assert_eq!(result.known_file_count, 1);
        let malformed = radarr_inventory(&[json!({"id":"bad","hasFile":true,"size":99})]);
        assert_eq!(malformed.complete_bytes, None);
        assert_eq!(malformed.invalid_identity_count, 1);
    }

    #[test]
    fn sonarr_counts_files_not_episodes() {
        let result = sonarr_inventory(&[
            json!({"id":1,"size":200,"mediaInfo":{"videoCodec":"HEVC"}}),
            json!({"id":2,"size":100,"mediaInfo":{"videoCodec":"AV1"}}),
        ]);
        assert_eq!(result.file_count, 2);
        assert_eq!(result.complete_bytes, Some(300));
        assert_eq!(result.codecs[&Codec::H265], 1);
    }

    #[test]
    fn library_subtotals_do_not_turn_unknown_sizes_into_zeroes() {
        let result = radarr_inventory(&[
            json!({"id":1,"hasFile":true,"size":100,"rootFolderPath":"/films"}),
            json!({"id":2,"hasFile":true,"size":null,"rootFolderPath":"/films"}),
            json!({"id":3,"hasFile":true,"size":200,"rootFolderPath":"/animation"}),
        ]);
        assert_eq!(result.libraries["/films"].known_bytes, Some(100));
        assert_eq!(result.libraries["/films"].complete_bytes, None);
        assert_eq!(result.libraries["/animation"].complete_bytes, Some(200));
        assert_eq!(result.complete_bytes, None);
    }

    #[test]
    fn largest_files_are_review_candidates_without_invented_savings() {
        let result = radarr_inventory(&[
            json!({"id":3,"hasFile":true,"size":800,"videoCodec":"AV1"}),
            json!({"id":2,"hasFile":true,"size":900,"videoCodec":"H264"}),
            json!({"id":1,"hasFile":true,"size":900,"videoCodec":"HEVC"}),
            json!({"id":4,"hasFile":true,"size":null}),
        ]);
        assert_eq!(
            result.largest.iter().map(|m| m.id).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert!(result.largest[0].av1_review);
        assert!(!result.largest[2].av1_review);
        assert!(result.largest.iter().all(|m| m.savings_bytes.is_none()));
    }

    #[test]
    fn global_sonarr_counts_files_by_library_without_adding_episodes() {
        let series = vec![
            json!({"id": 10, "rootFolderPath": "/shows/A"}),
            json!({"id": 20, "rootFolderPath": "/shows/B"}),
        ];
        let files = vec![
            json!({"id": 1, "seriesId": 10, "size": 300,
                    "mediaInfo": {"videoCodec": "AV1"}, "quality": {"quality": {"name": "WEB-1080p"}}}),
            json!({"id": 2, "seriesId": 20, "size": 200,
                    "mediaInfo": {"videoCodec": "HEVC"}, "quality": {"quality": {"name": "WEB-2160p"}}}),
        ];
        let inventory = sonarr_global_inventory(&series, &files, &[]);
        assert_eq!(inventory.file_count, 2);
        assert_eq!(inventory.complete_bytes, Some(500));
        assert_eq!(inventory.libraries["/shows/A"].complete_bytes, Some(300));
        assert_eq!(inventory.libraries["/shows/B"].complete_bytes, Some(200));
        assert_eq!(inventory.codecs[&Codec::Av1], 1);
    }

    #[test]
    fn global_sonarr_never_claims_complete_totals_for_unknown_ownership() {
        let series = vec![json!({"id": 10, "rootFolderPath": "/shows"})];
        let files = vec![json!({"id": 1, "seriesId": 999, "size": 100})];
        let result = sonarr_global_inventory(&series, &files, &[]);
        assert_eq!(result.known_bytes, Some(100));
        assert_eq!(result.complete_bytes, None);
        assert_eq!(result.libraries["Non classés"].complete_bytes, None);
    }

    #[test]
    fn global_sonarr_duplicate_ids_and_missing_sizes_are_not_complete() {
        let series = vec![json!({"id": 10, "rootFolderPath": "/shows"})];
        let files = vec![
            json!({"id": 1, "seriesId": 10, "size": 100}),
            json!({"id": 1, "seriesId": 10, "size": 100}),
            json!({"id": 2, "seriesId": 10, "size": null}),
        ];
        let result = sonarr_global_inventory(&series, &files, &[]);
        assert_eq!(result.file_count, 2);
        assert_eq!(result.duplicate_count, 1);
        assert_eq!(result.known_bytes, Some(100));
        assert_eq!(result.complete_bytes, None);
    }

    #[test]
    fn huge_values_never_overflow_into_a_plausible_total() {
        let result = radarr_inventory(&[
            json!({"id":1,"hasFile":true,"size":u64::MAX}),
            json!({"id":2,"hasFile":true,"size":12}),
        ]);
        assert_eq!(result.complete_bytes, None);
        assert_eq!(result.known_bytes, None);
    }
}

#[path = "media_doctor.rs"]
pub(crate) mod media_doctor;
