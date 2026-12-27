//! Bound the index by requested identities, independent of catalogue size.
use super::*;
use std::collections::HashMap;

#[derive(Clone, Copy)]
pub(super) enum Evidence<'a> {
    Unavailable,
    Incomplete,
    Missing,
    Unique(&'a Value),
    Ambiguous,
}

pub(super) struct Index<'a> {
    entries: HashMap<u64, Evidence<'a>>,
    available: bool,
    incomplete: bool,
}

impl<'a> Index<'a> {
    /// Keep positive evidence separate from coverage of unmatched IDs.
    pub(super) fn new(
        catalog: Option<&'a Value>,
        key: &str,
        field: &str,
        requested: impl Iterator<Item = u64>,
    ) -> Self {
        let rows = catalog
            .filter(|value| value["error"].is_null())
            .and_then(|value| value[key].as_array());
        let mut entries: HashMap<_, _> = requested.map(|id| (id, Evidence::Missing)).collect();
        let mut incomplete = false;
        for row in rows.into_iter().flatten() {
            let Some(id) = row[field].as_u64().filter(|id| *id > 0) else {
                incomplete = true;
                continue;
            };
            if let Some(entry) = entries.get_mut(&id) {
                *entry = match entry {
                    Evidence::Missing => Evidence::Unique(row),
                    _ => Evidence::Ambiguous,
                };
            }
        }
        Self {
            entries,
            available: rows.is_some(),
            incomplete,
        }
    }

    pub(super) fn coverage(&self) -> &'static str {
        if !self.available {
            "unavailable"
        } else if self.incomplete {
            "partial"
        } else {
            "confirmed"
        }
    }

    pub(super) fn get(&self, id: u64) -> Evidence<'a> {
        if !self.available {
            return Evidence::Unavailable;
        }
        match self.entries.get(&id).copied() {
            Some(Evidence::Missing) if self.incomplete => Evidence::Incomplete,
            Some(entry) => entry,
            None => Evidence::Unavailable,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambiguous_and_invalid_rows_do_not_prove_presence_or_absence() {
        let args = compare::parse(json!({"items":[
            {"mediaType":"movie","externalId":1,"title":"A"},
            {"mediaType":"movie","externalId":2,"title":"B"},
            {"mediaType":"series","externalId":1,"title":"A"}
        ]}))
        .unwrap();
        let movies = json!({"movies":[{"tmdbId":1,"hasFile":true},{"tmdbId":1},{}]});
        let series = json!({"series":[{"tvdbId":1},{"tvdbId":0}]});
        let result = compare::project(&args, Some(&movies), Some(&series));
        assert_eq!(result["results"][0]["status"], "ambiguousExternalId");
        assert_eq!(result["results"][1]["status"], "identityCoverageIncomplete");
        assert_eq!(result["results"][2]["status"], "trackedInSonarr");
        assert_eq!(result["availability"], "partial");
        let args = collections::parse(json!({"name":"Example","items":[
            {"tmdbId":1,"title":"A"},{"tmdbId":2,"title":"B"}
        ]}))
        .unwrap();
        let audit = collections::project(&args, Some(&movies));
        assert_eq!(audit["counts"]["unverified"], 2);
        assert_eq!(audit["counts"]["notTracked"], 0);
        let error = json!({"movies":[],"error":"hidden"});
        let audit = collections::project(&args, Some(&error));
        assert_eq!(audit["availability"], "unavailable");
        assert!(!audit.to_string().contains("hidden"));
    }
}
