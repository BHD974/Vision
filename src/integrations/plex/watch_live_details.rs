//! Bounded exact-item metadata; never project media paths, keys or raw payloads.
use super::watch_status::metadata;
use super::*;

const MAX_TAGS: usize = 64;
const MAX_MEDIA: usize = 8;
const MAX_PARTS: usize = 16;
const MAX_STREAMS: usize = 64;

fn label(row: &Value, key: &str) -> Option<String> {
    row[key]
        .as_str()
        .filter(|text| metadata::valid_label(text, 128))
        .map(str::to_owned)
}

pub(super) fn tags(row: &Value, key: &str) -> Option<Vec<String>> {
    let entries = row[key].as_array()?;
    if entries.len() > MAX_TAGS {
        return None;
    }
    entries.iter().map(|entry| label(entry, "tag")).collect()
}

fn bounded_rows<'a>(row: &'a Value, key: &str, max: usize) -> Option<&'a [Value]> {
    let rows = row[key].as_array()?;
    (rows.len() <= max && rows.iter().all(Value::is_object)).then_some(rows.as_slice())
}

fn video_evidence(stream: &Value) -> Value {
    let transfer = match stream["colorTrc"].as_str() {
        Some("smpte2084") => Some("PQ"),
        Some("arib-std-b67") => Some("HLG"),
        _ => None,
    };
    let profile = stream["DOVIProfile"].as_u64().filter(|n| *n <= 15);
    let present = match &stream["DOVIPresent"] {
        Value::Bool(v) => Some(*v),
        v if *v == 1 => Some(true),
        v if *v == 0 => Some(false),
        _ => None,
    };
    let conflict = present == Some(false) && profile.is_some();
    json!({"source":"plexStream","transfer":transfer,"dolbyVisionProfile":profile,
        "dolbyVision":if conflict {None} else {present},"contradictory":conflict,
        "hdr10Plus":null,"hdr10":null})
}

/// Only an explicit provider classification can establish anime here.
pub(super) fn animation(row: &Value) -> Value {
    let genres = metadata::live_genres(row);
    let countries = tags(row, "Country");
    let has_tag = |name: &str| {
        genres
            .as_ref()
            .map(|tags| tags.iter().any(|tag| tag.eq_ignore_ascii_case(name)))
    };
    let anime = has_tag("anime");
    let animated = has_tag("animation");
    let manga = has_tag("manga");
    let origin = countries.as_deref().and_then(|tags| match tags {
        [one] => Some(one.as_str()),
        _ => None,
    });
    let japanese =
        origin.map(|name| matches!(name.to_lowercase().as_str(), "japan" | "japon" | "jp"));
    let classification = match (anime, animated, japanese) {
        (Some(true), _, Some(true)) => "anime",
        (_, Some(true), Some(true)) => "japaneseAnimation",
        (_, Some(true), Some(false)) if anime != Some(true) => "nonJapaneseAnimation",
        _ => "unknown",
    };
    json!({"classification":classification,"providerAnimeTag":anime,
        "providerAnimationTag":animated,"providerMangaTag":manga,"soleJapaneseOrigin":japanese,
        "countries":countries,"source":"plexGenreAndCountry"})
}

fn streams(part: &Value) -> Option<Vec<Value>> {
    bounded_rows(part, "Stream", MAX_STREAMS)?
        .iter()
        .map(|stream| {
            let kind = match stream["streamType"].as_u64()? {
                1 => "video",
                2 => "audio",
                3 => "subtitle",
                _ => "other",
            };
            Some(json!({
                "type":kind,"codec":label(stream,"codec"),
                "language":label(stream,"language"),"languageCode":label(stream,"languageCode"),
                "channels":stream["channels"].as_u64(),
                "bitDepth":stream["bitDepth"].as_u64(),
                "colorTrc":label(stream,"colorTrc"),"colorSpace":label(stream,"colorSpace"),
                "videoEvidence":(kind=="video").then(||video_evidence(stream)),
                "colorPrimaries":label(stream,"colorPrimaries")
            }))
        })
        .collect()
}

fn media(row: &Value) -> Option<Vec<Value>> {
    let rows = bounded_rows(row, "Media", MAX_MEDIA)?;
    Some(
        rows.iter()
            .map(|item| {
                let parts = bounded_rows(item, "Part", MAX_PARTS).map(|parts| {
                    parts
                        .iter()
                        .map(|part| json!({"sizeBytes":part["size"].as_u64(),"streams":streams(part)}))
                        .collect::<Vec<_>>()
                });
                json!({
                    "videoCodec":label(item,"videoCodec"),"audioCodec":label(item,"audioCodec"),
                    "resolution":label(item,"videoResolution"),"container":label(item,"container"),
                    "width":item["width"].as_u64(),"height":item["height"].as_u64(),
                    "bitrateKbps":item["bitrate"].as_u64(),"parts":parts
                })
            })
            .collect(),
    )
}

/// Projects only explicit descriptive and technical metadata from the exact Plex item.
pub(super) fn project(row: &Value) -> Value {
    json!({
        "actors":tags(row,"Role"),"directors":tags(row,"Director"),
        "writers":tags(row,"Writer"),"countries":tags(row,"Country"),
        "durationMs":row["duration"].as_u64(),
        "summary":row["summary"].as_str().filter(|s| metadata::valid_label(s,4096)),
        "originalTitle":label(row,"originalTitle"),"contentRating":label(row,"contentRating"),
        "rating":row["rating"].as_f64(),"audienceRating":row["audienceRating"].as_f64(),
        "originallyAvailableAt":label(row,"originallyAvailableAt"),
        "collections":tags(row,"Collection"),"labels":tags(row,"Label"),
        "animationEvidence":animation(row),"physicalDeduplicationEstablished":false,
        "sizeScope":"logicalParts","media":media(row),"technicalCompletenessEstablished":false
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evidence_requires_consistent_explicit_fields() {
        let pq = video_evidence(&json!({"colorTrc":"smpte2084","colorPrimaries":"bt2020"}));
        assert_eq!(pq["transfer"], "PQ");
        assert!(pq["hdr10Plus"].is_null());
        assert!(pq["dolbyVision"].is_null());
        let dv = video_evidence(&json!({"DOVIPresent":true,"DOVIProfile":8}));
        assert_eq!(dv["dolbyVision"], true);
        let bad = video_evidence(&json!({"DOVIPresent":false,"DOVIProfile":8}));
        assert!(bad["dolbyVision"].is_null());
        assert_eq!(bad["contradictory"], true);
        let mut row = json!({"Genre":[{"tag":"Anime"}],"Country":[{"tag":"Japan"}]});
        assert_eq!(animation(&row)["classification"], "anime");
        row["Country"] = json!([{"tag":"Japan"},{"tag":"France"}]);
        assert_eq!(animation(&row)["classification"], "unknown");
        let jp = json!({"Genre":[{"tag":"Animation"},{"tag":"Manga"}],"Country":[{"tag":"Japon"}]});
        assert_eq!(animation(&jp)["classification"], "japaneseAnimation");
        let other = json!({"Genre":[{"tag":"Animation"}],"Country":[{"tag":"France"}]});
        assert_eq!(animation(&other)["classification"], "nonJapaneseAnimation");
        let manga = json!({"Genre":[{"tag":"Manga"}],"Country":[{"tag":"Japan"}]});
        assert_eq!(animation(&manga)["classification"], "unknown");
        assert_eq!(animation(&manga)["providerMangaTag"], true);
        let parts = json!({"Media":[{"Part":[{"size":12},{"size":12},{"size":"invalid"}]}]});
        let result = project(&parts);
        assert_eq!(result["physicalDeduplicationEstablished"], false);
        assert!(result["media"][0]["parts"][2]["sizeBytes"].is_null());
    }

    #[test]
    fn projects_explicit_credits_and_streams_without_private_fields() {
        let row = json!({
            "Role":[{"tag":"Actor","thumb":"private-url"}],
            "Director":[{"tag":"Director"}],
            "Media":[{"videoCodec":"av1","videoResolution":"1080","Part":[{
                "file":"/private/media","size":1000,"Stream":[
                    {"streamType":1,"codec":"av1","colorTrc":"smpte2084","key":"private-key"},
                    {"streamType":2,"codec":"ac3","languageCode":"fra","channels":6},
                    {"streamType":3,"codec":"srt","languageCode":"eng"}
                ]
            }]}]
        });
        let result = project(&row);
        assert_eq!(result["actors"], json!(["Actor"]));
        assert_eq!(result["directors"], json!(["Director"]));
        assert!(result["writers"].is_null());
        let streams = &result["media"][0]["parts"][0]["streams"];
        assert_eq!(streams[0]["colorTrc"], "smpte2084");
        assert_eq!(streams[1]["languageCode"], "fra");
        assert_eq!(streams[2]["type"], "subtitle");
        assert!(!result.to_string().contains("private"));
        assert_eq!(result["technicalCompletenessEstablished"], false);
        assert!(project(&json!({"Media":[]}))["media"]
            .as_array()
            .unwrap()
            .is_empty());
        assert!(project(&json!({}))["media"].is_null());
    }
}
