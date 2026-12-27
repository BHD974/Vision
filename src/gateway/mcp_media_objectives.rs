//! Read-only effective quality objectives, preserving Vision inheritance.
use super::*;

fn combine(base: Option<Vec<Vec<String>>>, profile: Option<&Value>) -> Option<Vec<Vec<String>>> {
    let Some(profile) = profile else {
        return base;
    };
    let groups: Vec<Vec<String>> = serde_json::from_value(profile.get("groups")?.clone()).ok()?;
    if !profile["additive"].as_bool().unwrap_or(false) {
        return Some(groups);
    }
    let mut combined = base?;
    let mut seen = std::collections::BTreeSet::new();
    combined.extend(groups);
    combined.retain(|group| {
        let mut key: Vec<_> = group
            .iter()
            .map(|term| term.trim().to_lowercase())
            .collect();
        key.sort();
        key.dedup();
        seen.insert(key)
    });
    Some(combined)
}

pub(super) async fn movie_groups(c: Shared, movie: &Value, id: u64) -> Value {
    MovieProfiles::load(c).await.evaluate(movie, id)
}

pub(super) struct MovieProfiles {
    base: Option<Vec<Vec<String>>>,
    libraries: Option<Value>,
    movies: Option<Value>,
}

impl MovieProfiles {
    pub(super) async fn load(c: Shared) -> Self {
        let (global, libraries, movies) = tokio::join!(
            crate::objectives::get_quality_objectives(State(c.clone())),
            crate::objectives::get_library_objectives(State(c.clone())),
            crate::objectives::get_movie_objectives(State(c.clone())),
        );
        let base = global.ok().and_then(|Json(value)| {
            serde_json::from_value::<Vec<Vec<String>>>(value["groups"].clone()).ok()
        });
        Self {
            base,
            libraries: libraries.ok().map(|Json(value)| value),
            movies: movies.ok().map(|Json(value)| value),
        }
    }

    pub(super) fn evaluate(&self, movie: &Value, id: u64) -> Value {
        let inherited = self.libraries.as_ref().and_then(|value| {
            let profiles = value["libraries"].as_object()?;
            let root = movie["rootFolderPath"].as_str();
            if root.is_none() && !profiles.is_empty() {
                return None;
            }
            combine(self.base.clone(), root.and_then(|root| profiles.get(root)))
        });
        let effective = self.movies.as_ref().and_then(|value| {
            let profiles = value["movies"].as_object()?;
            combine(inherited, profiles.get(&id.to_string()))
        });
        match effective {
            Some(groups) => {
                let assessment = assess(movie, &groups);
                json!({"availability":"confirmed","groups":groups,"evaluated":true,"assessment":assessment})
            }
            None => json!({"availability":"unknown","groups":null,"evaluated":false}),
        }
    }
}

pub(super) async fn episode_groups(c: Shared, value: &Value, result: &Value) -> Value {
    let Ok(settings) = crate::objectives::read_sonarr_objectives(&c).await else {
        return json!({"availability":"unknown","evaluated":false});
    };
    evaluate_episode(&settings, value, &result["episode"], &result["file"])
}

/// Applies inherited objectives to one episode using a shared settings snapshot.
pub(super) fn evaluate_episode(
    settings: &crate::objectives::SonarrObjectives,
    value: &Value,
    episode: &Value,
    metadata: &Value,
) -> Value {
    let series = episode["seriesId"].as_u64().unwrap_or_default();
    let season = episode["seasonNumber"].as_u64();
    let id = episode["id"].as_u64().unwrap_or_default();
    let root = value["rootFolderPath"].as_str();
    let mut groups = Some(settings.groups.clone());
    if root.is_none()
        && settings
            .profiles
            .keys()
            .any(|key| key.starts_with("library:"))
    {
        groups = None;
    }
    let keys = [
        root.map(|root| format!("library:{root}")),
        Some(format!("series:{series}")),
        season.map(|season| format!("season:{series}:{season}")),
        Some(format!("episode:{series}:{id}")),
    ];
    for key in keys.into_iter().flatten() {
        let profile = settings
            .profiles
            .get(&key)
            .and_then(|p| serde_json::to_value(p).ok());
        groups = combine(groups, profile.as_ref());
    }
    let Some(groups) = groups else {
        return json!({"availability":"unknown","evaluated":false});
    };
    let mut file = metadata.clone();
    if let Some(fields) = file.as_object_mut() {
        fields.insert("hasFile".into(), episode["hasFile"].clone());
    }
    let assessment = if file.is_null() && episode["hasFile"] == true {
        json!({"status":"unknown","score":null,"reason":"fileMetadataUnavailable"})
    } else {
        assess(&file, &groups)
    };
    json!({"availability":"confirmed","groups":groups,"evaluated":true,"assessment":assessment})
}

fn normalize(value: &str) -> String {
    value
        .to_lowercase()
        .replace(|ch: char| !ch.is_alphanumeric() && ch != '+', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn matches(text: &str, term: &str) -> bool {
    let term = normalize(term);
    if term.is_empty() {
        return false;
    }
    let aliases: &[&[&str]] = &[
        &["2160p", "4k", "uhd"],
        &["1080p", "fhd"],
        &["dv", "dovi", "dolby vision"],
        &["hdr10+", "hdr10plus"],
        &["av1", "av01"],
        &["h264", "x264", "avc"],
        &["h265", "x265", "hevc"],
    ];
    let padded = format!(" {text} ");
    aliases
        .iter()
        .find(|group| group.contains(&term.as_str()))
        .map_or_else(
            || padded.contains(&format!(" {term} ")),
            |group| {
                group
                    .iter()
                    .any(|alias| padded.contains(&format!(" {alias} ")))
            },
        )
}

pub(super) fn assess(movie: &Value, groups: &[Vec<String>]) -> Value {
    if movie["hasFile"].as_bool() != Some(true) || groups.is_empty() {
        return json!({"status":"unconfigured","score":null});
    }
    let mut recognized = Vec::new();
    let mut unknown = Vec::new();
    let mut missing = Vec::new();
    let kinds: &[(&[&str], &[&str])] = &[
        (
            &["2160p", "4k", "uhd", "1080p", "fhd", "720p", "480p"],
            &["quality"],
        ),
        (
            &[
                "av1", "av01", "h264", "x264", "avc", "h265", "x265", "hevc", "vp9", "mpeg2", "vc1",
            ],
            &["videoCodec"],
        ),
        (
            &[
                "dv",
                "dovi",
                "dolby vision",
                "hdr10+",
                "hdr10plus",
                "hdr10",
                "hdr",
                "sdr",
                "hlg",
            ],
            &["videoDynamicRange", "videoDynamicRangeType"],
        ),
    ];
    for group in groups {
        let label = group.join(" | ");
        let evidence = kinds.iter().find_map(|(terms, fields)| {
            if !group
                .iter()
                .all(|term| terms.contains(&normalize(term).as_str()))
            {
                return None;
            }
            let text = normalize(
                &fields
                    .iter()
                    .filter_map(|field| movie[*field].as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
            );
            terms
                .iter()
                .any(|term| matches(&text, term))
                .then_some(text)
        });
        if let Some(text) = evidence {
            if group.iter().any(|term| matches(&text, term)) {
                recognized.push(label);
            } else {
                missing.push(label);
            }
        } else {
            unknown.push(label);
        }
    }
    let total = groups.len();
    let percent = |count: usize| (100 * count + total / 2) / total;
    json!({"status":if !missing.is_empty() {"upgrade"} else if !unknown.is_empty() {"unknown"} else {"satisfied"},
        "score":percent(recognized.len()),"maximum":percent(recognized.len()+unknown.len()),
        "recognized":recognized,"missing":missing,"unknown":unknown,"metadataOnly":true})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn score_distinguishes_missing_and_unknown() {
        let movie = json!({"hasFile":true,"quality":"Bluray-1080p","videoCodec":"HEVC"});
        let groups = vec![vec!["1080p".into()], vec!["AV1".into()], vec!["VFF".into()]];
        let result = assess(&movie, &groups);
        assert_eq!(result["score"], 33);
        assert_eq!(result["maximum"], 67);
        assert_eq!(result["missing"], json!(["AV1"]));
        assert_eq!(result["unknown"], json!(["VFF"]));
    }

    #[test]
    fn replacement_and_additive_inheritance() {
        let base = Some(vec![vec!["AV1".to_owned()]]);
        let additive = json!({"additive":true,"groups":[["av1"],["HDR10+"]]});
        let replacement = json!({"additive":false,"groups":[["1080p"]]});
        assert_eq!(combine(base.clone(), Some(&additive)).unwrap().len(), 2);
        assert!(combine(None, Some(&additive)).is_none());
        assert_eq!(combine(base, Some(&replacement)).unwrap()[0], ["1080p"]);
    }
}
