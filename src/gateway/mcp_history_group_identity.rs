//! Conservative cross-provider series identity links; no title-based joins.
use super::*;

#[derive(Default)]
pub(super) struct Links {
    tvdb_to_tmdb: BTreeMap<u64, BTreeSet<u64>>,
    tmdb_to_tvdb: BTreeMap<u64, BTreeSet<u64>>,
}

fn ids(item: &Value, prefix: &str, field: &str, catalogue_field: &str) -> BTreeSet<u64> {
    let mut result = BTreeSet::new();
    if let Some(id) = item[field].as_u64().filter(|id| *id > 0) {
        result.insert(id);
    }
    for value in item["externalIds"].as_array().into_iter().flatten() {
        if let Some(id) = value
            .as_str()
            .and_then(|value| value.strip_prefix(prefix))
            .and_then(|value| value.parse::<u64>().ok())
            .filter(|id| *id > 0)
        {
            result.insert(id);
        }
    }
    if item["catalogue"]["availability"] == "confirmed" {
        if let Some(id) = item["catalogue"][catalogue_field]
            .as_u64()
            .filter(|id| *id > 0)
        {
            result.insert(id);
        }
    }
    result
}

fn series_ids(item: &Value) -> (BTreeSet<u64>, BTreeSet<u64>) {
    (
        ids(item, "tvdb://", "seriesTvdbId", "tvdbId"),
        ids(item, "tmdb://", "seriesTmdbId", "tmdbId"),
    )
}

impl Links {
    pub(super) fn new(items: &[Value]) -> Self {
        let mut links = Self::default();
        for item in items.iter().filter(|item| item["kind"] == "episode") {
            let (tvdb, tmdb) = series_ids(item);
            for t in &tvdb {
                for m in &tmdb {
                    links.tvdb_to_tmdb.entry(*t).or_default().insert(*m);
                    links.tmdb_to_tvdb.entry(*m).or_default().insert(*t);
                }
            }
        }
        links
    }

    pub(super) fn key(
        &self,
        item: &Value,
        kind: &str,
        arr_id: Option<u64>,
        plex_id: Option<u64>,
    ) -> Option<String> {
        if kind == "movie" {
            let tmdb = ids(item, "tmdb://", "tmdbId", "tmdbId");
            if tmdb.len() > 1 {
                return None;
            }
            if let Some(id) = tmdb.first() {
                return Some(format!("tmdb:{id}"));
            }
        } else {
            let (tvdb, tmdb) = series_ids(item);
            if tvdb.len() > 1 || tmdb.len() > 1 {
                return None;
            }
            if let Some(t) = tvdb.first() {
                if self.tvdb_to_tmdb.get(t).is_some_and(|ids| ids.len() > 1) {
                    return None;
                }
                if let Some(m) = self.tvdb_to_tmdb.get(t).and_then(|ids| ids.first()) {
                    if self.tmdb_to_tvdb.get(m).is_some_and(|ids| ids.len() > 1) {
                        return None;
                    }
                }
                return Some(format!("tvdb:{t}"));
            }
            if let Some(m) = tmdb.first() {
                if let Some(tvdb) = self.tmdb_to_tvdb.get(m) {
                    if tvdb.len() != 1 {
                        return None;
                    }
                    let t = tvdb.first()?;
                    if self.tvdb_to_tmdb.get(t).is_some_and(|ids| ids.len() > 1) {
                        return None;
                    }
                    return Some(format!("tvdb:{t}"));
                }
                return Some(format!("tmdb:{m}"));
            }
        }
        arr_id
            .map(|id| format!("arr:{id}"))
            .or_else(|| plex_id.map(|id| format!("plex:{id}")))
    }
}
