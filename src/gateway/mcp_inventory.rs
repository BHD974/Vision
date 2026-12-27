//! Read-only media inventory. Offsets count scanned files, including nonmatches.
use super::*;

#[path = "mcp_inventory_sonarr.rs"]
mod sonarr;

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Source {
    #[default]
    Radarr,
    Sonarr,
}

const SCAN_LIMIT: usize = 200;
const PAGE_SIZE: usize = 50;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Filters {
    #[serde(default)]
    offset: usize,
    #[serde(default)]
    source: Source,
    series_id: Option<u64>,
    series_offset: Option<usize>,
    codec: Option<Codec>,
    french: Option<Evidence>,
    multi: Option<Evidence>,
    vff: Option<Evidence>,
    vfq: Option<Evidence>,
    original_version: Option<Evidence>,
    language: Option<String>,
    min_score: Option<u64>,
    max_score: Option<u64>,
    objective: Option<Objective>,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Codec {
    Av1,
    NonAv1,
    Unknown,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Evidence {
    Present,
    Absent,
    Unknown,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Objective {
    Satisfied,
    Upgrade,
    Unconfigured,
    Unknown,
}

fn codec(value: &Value) -> Codec {
    let raw = value.as_str().unwrap_or_default();
    let name = raw.trim().to_ascii_lowercase();
    match name.as_str() {
        "av1" | "av01" => Codec::Av1,
        "h264" | "h.264" | "avc" | "x264" | "h265" | "h.265" | "x265" | "hevc" | "vp9"
        | "mpeg2" | "mpeg-2" | "vc1" | "vc-1" => Codec::NonAv1,
        _ => Codec::Unknown,
    }
}

fn evidence(filter: Option<&Evidence>, value: &Value) -> bool {
    match filter {
        Some(Evidence::Present) => value == true,
        Some(Evidence::Absent) => value == false,
        Some(Evidence::Unknown) => value.is_null(),
        None => true,
    }
}

impl Filters {
    fn accepts(&self, movie: &Value, audio: &Value, assessment: &Value) -> bool {
        let status = assessment["status"].as_str().unwrap_or("unknown");
        let score = assessment["score"].as_u64();
        let below = |min| score.is_none_or(|s| s < min);
        let above = |max| score.is_none_or(|s| s > max);
        if self.min_score.is_some_and(below) || self.max_score.is_some_and(above) {
            return false;
        }
        if let Some(language) = &self.language {
            let codes = audio["languages"].as_array();
            if !codes.is_some_and(|list| list.iter().any(|code| code == language.as_str())) {
                return false;
            }
        }
        let video = codec(&movie["videoCodec"]);
        let matches_codec = self.codec.as_ref().is_none_or(|c| *c == video);
        let objective = match self.objective {
            Some(Objective::Satisfied) => status == "satisfied",
            Some(Objective::Upgrade) => status == "upgrade",
            Some(Objective::Unconfigured) => status == "unconfigured",
            Some(Objective::Unknown) => status == "unknown",
            None => true,
        };
        matches_codec
            && objective
            && evidence(self.french.as_ref(), &audio["french"])
            && evidence(self.vff.as_ref(), &audio["vff"])
            && evidence(self.vfq.as_ref(), &audio["vfq"])
            && evidence(self.original_version.as_ref(), &audio["originalVersion"])
            && evidence(self.multi.as_ref(), &audio["multi"])
    }
}

fn page(movies: &[Value], filters: &Filters, evaluate: impl Fn(&Value, u64) -> Value) -> Value {
    let mut files: Vec<_> = movies
        .iter()
        .filter(|m| m["hasFile"] == true)
        .filter_map(|m| Some((m["id"].as_u64().filter(|id| *id > 0)?, m)))
        .collect();
    files.sort_unstable_by_key(|(id, _)| *id);
    let original = files.len();
    let duplicates: std::collections::HashSet<_> = files
        .windows(2)
        .filter(|pair| pair[0].0 == pair[1].0)
        .map(|pair| pair[0].0)
        .collect();
    files.retain(|(id, _)| !duplicates.contains(id));
    let total = files.len();
    let mut rows = Vec::new();
    let mut scanned = 0;
    for (id, movie) in files.into_iter().skip(filters.offset).take(SCAN_LIMIT) {
        scanned += 1;
        let audio = audio::assessment(movie.get("audioLanguages"));
        let goals = evaluate(movie, id);
        let assessment = &goals["assessment"];
        let status = assessment["status"].as_str().unwrap_or("unknown");
        if !filters.accepts(movie, &audio, assessment) {
            continue;
        }
        rows.push(json!({
            "id":id,"title":movie["title"],"year":movie["year"],"tmdbId":movie["tmdbId"],
            "quality":movie["quality"],"videoCodec":movie["videoCodec"],"audioAssessment":audio,
            "objective":status,"scoreSource":"visionObjectives",
            "score":assessment["score"],"maximum":assessment["maximum"]
        }));
        if rows.len() == PAGE_SIZE {
            break;
        }
    }
    let next = filters.offset.saturating_add(scanned);
    json!({"availability":if duplicates.is_empty() {"confirmed"} else {"partial"},
        "source":"radarr","scope":"moviesWithFileAndId","ambiguousRowsExcluded":original-total,
        "freshnessEstablished":false,
        "catalogRows":movies.len(),"totalFiles":total,"offset":filters.offset,"scanned":scanned,
        "nextOffset":(next < total).then_some(next),"matches":rows,"readOnly":true,
        "metadataOnly":true,"snapshotStable":false})
}

/// Evaluates one bounded page with a single load of inherited objective settings.
pub(in crate::gateway::mcp) async fn run(c: Shared, args: Value) -> Option<Value> {
    let filters: Filters = serde_json::from_value(args).ok()?;
    let maximum = filters.max_score.unwrap_or(100);
    if maximum > 100 || filters.min_score.unwrap_or(0) > maximum {
        return None;
    }
    match filters.language.as_deref() {
        None | Some("fr" | "en" | "ja" | "es" | "de" | "it" | "ko" | "zh") => {}
        _ => return None,
    }
    match filters.source {
        Source::Radarr if filters.series_id.is_some() || filters.series_offset.is_some() => {
            return None;
        }
        Source::Sonarr if filters.series_id == Some(0) => return None,
        Source::Sonarr if filters.series_id.is_some() && filters.series_offset.is_some() => {
            return None;
        }
        _ => {}
    }
    let read = async {
        if matches!(filters.source, Source::Sonarr) {
            return sonarr::scan(c.clone(), &filters).await;
        }
        let (catalog, profiles) = tokio::join!(
            crate::radarr_catalog::radarr_movies(State(c.clone())),
            objectives::MovieProfiles::load(c.clone())
        );
        let Json(value) = catalog.ok()?;
        let movies = value["movies"].as_array()?;
        Some(page(movies, &filters, |m, id| profiles.evaluate(m, id)))
    };
    let response = tokio::time::timeout(std::time::Duration::from_secs(12), read).await;
    Some(match response {
        Ok(Some(value)) => value,
        Ok(None) => json!({"availability":"unavailable","reason":"catalogUnavailable"}),
        Err(_) => json!({"availability":"unavailable","reason":"timeout"}),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn invalid_score_ranges_are_rejected_before_catalog_access() {
        let c = crate::router_tests::test_state(&std::env::temp_dir());
        for args in [
            json!({"minScore":-1}),
            json!({"maxScore":101}),
            json!({"minScore":101}),
            json!({"source":"sonarr","minScore":51,"maxScore":50}),
        ] {
            assert!(run(c.clone(), args).await.is_none());
        }
    }

    #[test]
    fn inventory_requires_explicit_variants_and_known_scores() {
        let filters: Filters = serde_json::from_value(json!({
            "language":"en","vff":"present","vfq":"unknown","originalVersion":"present",
            "minScore":40,"maxScore":50
        }))
        .unwrap();
        let file = json!({});
        let audio = audio::assessment(Some(&json!("VFF/eng/VO")));
        for score in [40, 50] {
            assert!(filters.accepts(&file, &audio, &json!({"score":score})));
        }
        for score in [json!(39), json!(51), Value::Null] {
            assert!(!filters.accepts(&file, &audio, &json!({"score":score})));
        }
        for raw in ["fra/eng/VO", "VFF/eng", "VFF/ita/VO", "VFF/VFQ/eng/VO"] {
            let audio = audio::assessment(Some(&json!(raw)));
            assert!(!filters.accepts(&file, &audio, &json!({"score":45})));
        }
    }

    #[test]
    fn unknown_metadata_is_not_negative_evidence() {
        let filters: Filters = serde_json::from_value(json!({
            "codec":"nonAv1","french":"absent","objective":"upgrade"
        }))
        .unwrap();
        let data = json!([
            {"id":1,"hasFile":true,"audioLanguages":"eng"},
            {"id":2,"hasFile":true,"videoCodec":"HEVC","audioLanguages":"eng/und"},
            {"id":3,"hasFile":true,"videoCodec":"AV1","audioLanguages":"eng"},
            {"id":4,"hasFile":true,"videoCodec":"HEVC","audioLanguages":"eng","path":"secret"}
        ]);
        let result = page(
            data.as_array().unwrap(),
            &filters,
            |_, _| json!({"assessment":{"status":"upgrade","score":50}}),
        );
        assert_eq!(result["matches"].as_array().unwrap().len(), 1);
        assert_eq!(result["matches"][0]["id"], 4);
        assert_eq!(result["matches"][0]["score"], 50);
        assert!(!result.to_string().contains("secret"));
    }

    #[test]
    fn empty_filtered_page_keeps_cursor_and_sort_order() {
        let movies: Vec<_> = (1..=201)
            .rev()
            .map(|id| {
                let lang = if id == 201 { "fra" } else { "eng" };
                json!({"hasFile":true,"id":id,"audioLanguages":lang})
            })
            .collect();
        let mut filters = Filters {
            french: Some(Evidence::Present),
            ..Default::default()
        };
        let repeated = vec![movies[0].clone(); 2];
        let ambiguous = page(&repeated, &filters, |_, _| Value::Null);
        assert_eq!(ambiguous["ambiguousRowsExcluded"], 2);
        assert_eq!(ambiguous["availability"], "partial");
        assert_eq!(ambiguous["totalFiles"], 0);
        let first = page(&movies, &filters, |_, _| Value::Null);
        assert_eq!(first["matches"], json!([]));
        assert_eq!(first["nextOffset"], 200);
        filters.offset = 200;
        let last = page(&movies, &filters, |_, _| Value::Null);
        assert_eq!(last["matches"][0]["id"], 201);
        assert!(last["nextOffset"].is_null());
        assert_eq!(last["matches"][0]["objective"], "unknown");
    }
}
