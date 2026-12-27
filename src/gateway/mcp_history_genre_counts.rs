//! Count observations before applying a filter. Never echo arbitrary provider keys.
use super::*;

#[derive(Default)]
struct Counts {
    total: usize,
    tagged: usize,
    empty: usize,
}

impl Counts {
    fn record(&mut self, tagged: bool, empty: bool) {
        self.total += 1;
        self.tagged += usize::from(tagged);
        self.empty += usize::from(empty);
    }

    fn view(&self) -> Value {
        let known = self.tagged + self.empty;
        json!({
            "considered":self.total,"withGenres":self.tagged,"withoutGenres":self.total-self.tagged,
            "known":known,"explicitlyEmpty":self.empty,"unknown":self.total-known
        })
    }
}

#[derive(Default)]
struct Breakdown {
    counts: Counts,
    kinds: BTreeMap<&'static str, Counts>,
}

impl Breakdown {
    fn record(&mut self, kind: &'static str, tagged: bool, empty: bool) {
        self.counts.record(tagged, empty);
        self.kinds.entry(kind).or_default().record(tagged, empty);
    }

    fn by_kind(&self) -> Value {
        let mut result = json!({});
        for (kind, counts) in &self.kinds {
            result[*kind] = counts.view();
        }
        result
    }
}

pub(super) fn summarize(items: &[Value], args: &Args) -> Value {
    let mut total = Breakdown::default();
    let mut sources = BTreeMap::<&str, Breakdown>::new();
    let dates = items
        .iter()
        .filter_map(|item| item["plexMetadata"]["observedAt"].as_u64());
    let oldest = dates.clone().min();
    let newest = dates.max();
    for item in items {
        let name = observation_source(item, args);
        let kind = match item["kind"].as_str() {
            Some("episode") => "episode",
            Some("movie") => "movie",
            Some("series") => "series",
            _ => "other",
        };
        let tagged = has_genres(&item["catalogue"]["genres"]);
        let empty = !tagged && item["catalogue"]["genreStatus"] == "explicitlyEmpty";
        total.record(kind, tagged, empty);
        sources.entry(name).or_default().record(kind, tagged, empty);
    }
    let by_source: Vec<_> = sources
        .into_iter()
        .map(|(name, source)| {
            let mut row = source.counts.view();
            row["source"] = json!(name);
            row["byKind"] = source.by_kind();
            row
        })
        .collect();
    let known = total.counts.tagged + total.counts.empty;
    json!({
        "bySource":by_source,"byKind":total.by_kind(),"considered":items.len(),
        "eventsWithGenres":total.counts.tagged,"eventsWithoutGenres":items.len()-total.counts.tagged,
        "absenceConclusive":false,"knownEvents":known,"unknownEvents":items.len()-known,
        "explicitlyEmptyEvents":total.counts.empty,"oldestPlexMetadataObservedAt":oldest,
        "newestPlexMetadataObservedAt":newest,"completeHistoryEstablished":false
    })
}
