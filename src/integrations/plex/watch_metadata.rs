//! Minimal local catalogue metadata; never store media paths or raw payloads.
use super::*;

pub(in crate::plex) fn valid_label(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max && !value.chars().any(char::is_control)
}

pub(super) fn valid_external_id(value: &str) -> bool {
    ["tmdb://", "imdb://", "tvdb://"].iter().any(|prefix| {
        value.strip_prefix(prefix).is_some_and(|id| {
            !id.is_empty() && id.len() <= 80 && id.bytes().all(|b| b.is_ascii_alphanumeric())
        })
    })
}

fn label(row: &Value, key: &str, max: usize) -> Option<String> {
    row[key]
        .as_str()
        .filter(|s| valid_label(s, max))
        .map(str::to_owned)
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Movie {
    title: Option<String>,
    year: Option<u64>,
    studio: Option<String>,
    collections: Option<Vec<String>>,
    external_ids: Option<Vec<String>>,
}

impl Movie {
    pub(super) fn project(row: &Value) -> Self {
        let collections = row["Collection"].as_array().and_then(|entries| {
            if entries.len() > 32 {
                return None;
            }
            entries
                .iter()
                .map(|entry| label(entry, "tag", 128))
                .collect()
        });
        let external_ids = row["Guid"].as_array().and_then(|entries| {
            if entries.len() > 8 {
                return None;
            }
            let ids: Vec<_> = super::super::history_ids::external_ids(row)
                .into_iter()
                .map(str::to_owned)
                .collect();
            (ids.len() == entries.len()).then_some(ids)
        });
        Self {
            title: label(row, "title", 512),
            year: row["year"].as_u64().filter(|n| (1800..=2200).contains(n)),
            studio: label(row, "studio", 128),
            collections,
            external_ids,
        }
    }

    #[cfg(test)]
    pub(super) fn valid(&self) -> bool {
        self.title.as_ref().is_none_or(|s| valid_label(s, 512))
            && self.year.is_none_or(|n| (1800..=2200).contains(&n))
            && self.studio.as_ref().is_none_or(|s| valid_label(s, 128))
            && self.collections.as_ref().is_none_or(|values| {
                values.len() <= 32 && values.iter().all(|s| valid_label(s, 128))
            })
            && self.external_ids.as_ref().is_none_or(|values| {
                values.len() <= 8 && values.iter().all(|s| valid_external_id(s))
            })
    }
}

/// Preserves complete observed genre tags; missing or truncated evidence stays unknown.
pub(in crate::plex) fn live_genres(row: &Value) -> Option<Vec<&str>> {
    let count = row["Genre"].as_array()?.len();
    let genres = super::super::history_ids::genres(row)?;
    (genres.len() == count).then_some(genres)
}

/// Tests an exact genre label without inferring a genre from a title.
pub(super) fn genre_matches(genres: Option<&[&str]>, genre: &Option<String>) -> bool {
    genre.as_ref().is_none_or(|query| {
        genres.is_some_and(|tags| tags.iter().any(|tag| genre_key(tag) == genre_key(query)))
    })
}

/// Validates genre labels by Unicode character count, as advertised in the schema.
pub(super) fn valid_genre_query(value: &str) -> bool {
    !value.trim().is_empty() && value.chars().count() <= 80 && !value.chars().any(char::is_control)
}

/// Normalizes genre aliases only, preserving original labels in all projections.
pub(super) fn genre_key(tag: &str) -> String {
    let key = tag.trim().to_lowercase();
    match key.as_str() {
        "isekaï" | "isekai\u{308}" => "isekai".into(),
        "fantastique" => "fantasy".into(),
        _ => key,
    }
}

fn eq(left: &str, right: &str) -> bool {
    left.trim().to_lowercase() == right.trim().to_lowercase()
}

pub(super) fn covered(
    movie: Option<&Movie>,
    studio: &Option<String>,
    collection: &Option<String>,
    external_id: &Option<String>,
) -> bool {
    studio
        .as_ref()
        .is_none_or(|_| movie.is_some_and(|m| m.studio.is_some()))
        && collection
            .as_ref()
            .is_none_or(|_| movie.is_some_and(|m| m.collections.is_some()))
        && external_id
            .as_ref()
            .is_none_or(|_| movie.is_some_and(|m| m.external_ids.is_some()))
}

pub(super) fn matches(
    movie: Option<&Movie>,
    studio: &Option<String>,
    collection: &Option<String>,
    external_id: &Option<String>,
) -> bool {
    studio.as_ref().is_none_or(|query| {
        movie
            .and_then(|m| m.studio.as_deref())
            .is_some_and(|s| eq(s, query))
    }) && collection.as_ref().is_none_or(|query| {
        movie
            .and_then(|m| m.collections.as_ref())
            .is_some_and(|values| values.iter().any(|s| eq(s, query)))
    }) && external_id.as_ref().is_none_or(|query| {
        movie
            .and_then(|m| m.external_ids.as_ref())
            .is_some_and(|values| values.contains(query))
    })
}

/// Projects current video flags without deriving a missing counter from history.
pub(in crate::plex) fn video_flag(row: &Value) -> Value {
    let count = |key: &str| numeric_field(&row[key]);
    let aggregate = matches!(row["type"].as_str(), Some("show" | "season"));
    let views = if aggregate { None } else { count("viewCount") };
    let leaves = if aggregate {
        count("leafCount")
            .zip(count("viewedLeafCount"))
            .filter(|(total, viewed)| *total > 0 && viewed <= total)
    } else {
        None
    };
    let status = if aggregate {
        match leaves {
            Some((_, 0)) => "unwatched",
            Some((total, viewed)) if total == viewed => "watched",
            Some(_) => "partiallyWatched",
            None => "unknown",
        }
    } else {
        match views {
            Some(0) => "unwatched",
            Some(_) => "watched",
            None => "unknown",
        }
    };
    let evidence = match (views, leaves) {
        (Some(_), _) => "viewCount",
        (_, Some(_)) => "leafCounts",
        _ => "insufficient",
    };
    json!({"watchStatus":status,"statusEvidence":evidence,"viewCount":views,
        "leafCount":leaves.map(|(total,_)|total),"viewedLeafCount":leaves.map(|(_,viewed)|viewed)})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_genres_distinguish_missing_empty_and_invalid_evidence() {
        assert!(live_genres(&json!({})).is_none());
        assert_eq!(live_genres(&json!({"Genre":[]})), Some(vec![]));
        let row = json!({"Genre":[{"tag":"Science Fiction"},{"tag":"Adventure"}]});
        let tags = live_genres(&row).unwrap();
        assert!(genre_matches(Some(&tags), &Some("science fiction".into())));
        assert!(!genre_matches(Some(&tags), &Some("Animation".into())));
        assert!(!genre_matches(None, &Some("Adventure".into())));
        assert!(live_genres(&json!({"Genre":[{"tag":"Adventure"},{"tag":12}]})).is_none());
    }

    #[test]
    fn exact_metadata_filters_never_guess_from_title_or_missing_tags() {
        let movie = Movie::project(&json!({
            "title":"Marvel in a title","year":2024,"studio":"Other Studio",
            "Collection":[{"tag":"Marvel Cinematic Universe"}],
            "Guid":[{"id":"tmdb://123"}],"Media":[{"Part":[{"file":"/private/path"}]}]
        }));
        let studio = Some("Marvel Studios".into());
        let collection = Some("marvel cinematic universe".into());
        let external = Some("tmdb://123".into());
        assert!(movie.valid());
        assert!(!matches(Some(&movie), &studio, &None, &None));
        assert!(matches(Some(&movie), &None, &collection, &external));
        assert!(!matches(None, &None, &collection, &None));
        assert!(!covered(None, &None, &collection, &None));
        assert!(covered(Some(&movie), &None, &collection, &external));
        assert!(!serde_json::to_string(&movie)
            .unwrap()
            .contains("/private/path"));
        let missing = Movie::project(&json!({"title":"Marvel"}));
        assert!(!covered(Some(&missing), &None, &collection, &external));
        assert!(!matches(Some(&missing), &None, &collection, &external));
        assert!(!valid_external_id("tmdb://123?token=secret"));
    }
}
