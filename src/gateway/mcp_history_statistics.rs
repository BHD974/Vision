//! Evidence counts over matching indexed observations, before pagination or grouping.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Counts {
    observations: usize,
    movie_observations: usize,
    episode_observations: usize,
    other_observations: usize,
    completed: usize,
    not_marked_complete: usize,
    unknown_completion: usize,
    unknown_date: usize,
    known_genre: usize,
    unknown_genre: usize,
    explicitly_empty_genre: usize,
}

impl Counts {
    fn record(&mut self, item: &Value, known_genre: bool, dated: bool) {
        self.observations += 1;
        match item["kind"].as_str() {
            Some("movie") => self.movie_observations += 1,
            Some("episode") => self.episode_observations += 1,
            _ => self.other_observations += 1,
        }
        match item["completion"].as_str() {
            Some("completed") => self.completed += 1,
            Some("notMarkedComplete") => self.not_marked_complete += 1,
            _ => self.unknown_completion += 1,
        }
        if !dated {
            self.unknown_date += 1;
        }
        if known_genre {
            self.known_genre += 1;
            if item["catalogue"]["genreStatus"] == "explicitlyEmpty" {
                self.explicitly_empty_genre += 1;
            }
        } else {
            self.unknown_genre += 1;
        }
    }
}

const MONTH_LIMIT: usize = 12;
const MONTH_GENRES: usize = 5;
const TOP_GENRES: usize = 20;

#[derive(Default)]
struct Month {
    observations: usize,
    completed: usize,
    genres: BTreeMap<String, usize>,
}

#[derive(Default)]
struct Activity {
    months: BTreeMap<String, Month>,
    hours: [usize; 24],
    omitted: bool,
}

impl Activity {
    fn record(&mut self, time: &str, genres: &BTreeSet<String>, completed: bool) {
        let Some(hour) = time.get(11..13).and_then(|v| v.parse::<usize>().ok()) else {
            return;
        };
        let Some(count) = self.hours.get_mut(hour) else {
            return;
        };
        *count += 1;
        let Some(key) = time.get(..7) else {
            return;
        };
        let month = self.months.entry(key.to_owned()).or_default();
        month.observations += 1;
        month.completed += usize::from(completed);
        for genre in genres {
            *month.genres.entry(genre.clone()).or_default() += 1;
        }
        if self.months.len() > MONTH_LIMIT {
            self.months.pop_first();
            self.omitted = true;
        }
    }

    fn report(self, unknown: usize) -> Value {
        let months: Vec<_> = self
            .months
            .into_iter()
            .rev()
            .map(|(month, counts)| {
                json!({"month":month,"observations":counts.observations,
                    "completed":counts.completed,"topGenres":rank(counts.genres, MONTH_GENRES)})
            })
            .collect();
        json!({"months":months,"earlierMonthsOmitted":self.omitted,"hours":self.hours,
            "unknownDate":unknown,"explicitPreferenceEstablished":false})
    }
}

fn rank(genres: BTreeMap<String, usize>, limit: usize) -> Vec<Value> {
    let mut genres: Vec<_> = genres.into_iter().collect();
    genres.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    genres
        .into_iter()
        .take(limit)
        .map(|(genre, observations)| json!({"genre":genre,"observations":observations}))
        .collect()
}

pub(super) fn summarize(items: &[Value], args: &Args) -> Value {
    let mut activity = Activity::default();
    let mut totals = Counts::default();
    let mut by_source = BTreeMap::<&str, Counts>::new();
    let mut genres = BTreeMap::<String, usize>::new();
    for item in items {
        let source = observation_source(item, args);
        let observed_genres: BTreeSet<_> = item["catalogue"]["genres"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(genre_key)
            .filter(|key| !key.is_empty())
            .collect();
        let known =
            !observed_genres.is_empty() || item["catalogue"]["genreStatus"] == "explicitlyEmpty";
        let time = history_utc::event_time(item);
        let dated = time.is_some();
        totals.record(item, known, dated);
        let counts = by_source.entry(source).or_default();
        counts.record(item, known, dated);
        if let Some(time) = time {
            activity.record(&time, &observed_genres, item["completion"] == "completed");
        }
        for genre in observed_genres {
            *genres.entry(genre).or_default() += 1;
        }
    }
    let distinct_genres = genres.len();
    let top_genres = rank(genres, TOP_GENRES);
    json!({"activityUtc":activity.report(totals.unknown_date),"scope":"matchedIndexedObservations","totals":totals,"bySource":by_source,
        "topGenres":top_genres,"distinctGenreLabels":distinct_genres,
        "genreCountsMayOverlap":true,"uniquePlayCountEstablished":false,
        "watchedDurationEstablished":false,"completeHistoryEstablished":false,
        "crossSourceDeduplicated":false,"jellyfinCountsAreSnapshots":true})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn habits_keep_undated_rows_separate_and_count_genre_aliases_once() {
        let args = parse(json!({"source":"plex","indexed":true})).unwrap();
        let items = [
            json!({"endedUtc":"2026-02-01T22:00:00Z","completion":"completed",
                "catalogue":{"genres":["Crime","Policier"]}}),
            json!({"endedUtc":"2026-01-31T23:59:59Z","resume":{"state":"atEnd"}}),
            json!({"endedUtc":"invalid","completion":"completed"}),
        ];
        let stats = summarize(&items, &args);
        let activity = &stats["activityUtc"];
        assert_eq!(activity["unknownDate"], 1);
        assert_eq!(activity["hours"][22], 1);
        assert_eq!(activity["hours"][23], 1);
        assert_eq!(activity["months"][0]["month"], "2026-02");
        assert_eq!(activity["months"][0]["topGenres"][0]["observations"], 1);
        assert_eq!(activity["months"][0]["completed"], 1);
        assert_eq!(activity["months"][1]["completed"], 0);
        assert_eq!(activity["explicitPreferenceEstablished"], false);
    }

    #[test]
    fn recent_observed_months_are_bounded_without_claiming_continuity() {
        let args = parse(json!({"source":"plex","indexed":true})).unwrap();
        let mut items = Vec::new();
        for year in 2000..=2020 {
            items.push(json!({"endedUtc":format!("{year}-01-01T12:00:00Z")}));
        }
        let stats = summarize(&items, &args);
        let activity = &stats["activityUtc"];
        assert_eq!(activity["months"].as_array().unwrap().len(), 12);
        assert_eq!(activity["months"][0]["month"], "2020-01");
        assert_eq!(activity["months"][11]["month"], "2009-01");
        assert_eq!(activity["earlierMonthsOmitted"], true);
        assert_eq!(activity["hours"][12], 21);
    }

    #[test]
    fn statistics_keep_unknown_completion_and_do_not_double_count_genre_aliases() {
        let args = parse(json!({"source":"plex","group":true,"combined":true})).unwrap();
        let items = [
            json!({"source":"plex","kind":"movie","completion":"unknown","viewedAt":1,
                "catalogue":{"genres":["Documentary","Documentaire","Crime"]}}),
            json!({"source":"quven","kind":"movie","completion":"completed",
                "catalogue":{"genres":["Documentary"]}}),
            json!({"source":"jellyfin","kind":"episode","completion":"notMarkedComplete"}),
        ];
        let report = summarize(&items, &args);
        assert_eq!(report["totals"]["observations"], 3);
        assert_eq!(report["totals"]["completed"], 1);
        assert_eq!(report["totals"]["notMarkedComplete"], 1);
        assert_eq!(report["totals"]["unknownCompletion"], 1);
        assert_eq!(report["totals"]["unknownGenre"], 1);
        assert_eq!(report["totals"]["unknownDate"], 2);
        assert_eq!(report["topGenres"][0]["genre"], "documentary");
        assert_eq!(report["topGenres"][0]["observations"], 2);
        assert_eq!(report["bySource"]["jellyfin"]["observations"], 1);
        assert_eq!(report["uniquePlayCountEstablished"], false);
        assert_eq!(report["watchedDurationEstablished"], false);
    }

    #[test]
    fn empty_statistics_do_not_claim_complete_history() {
        let args = parse(json!({"source":"plex","indexed":true})).unwrap();
        let report = summarize(&[], &args);
        assert_eq!(report["totals"]["observations"], 0);
        assert_eq!(report["completeHistoryEstablished"], false);
    }
}
