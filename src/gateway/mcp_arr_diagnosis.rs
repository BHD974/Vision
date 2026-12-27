//! Operational evidence, not download failure attribution or search authorization.
use super::*;

fn state(value: &Value, yes: &'static str, no: &'static str) -> &'static str {
    match value.as_bool() {
        Some(true) => yes,
        Some(false) => no,
        None => "unknown",
    }
}

fn effective_monitoring(item: &Value, parent: &Value) -> &'static str {
    match (item["monitored"].as_bool(), parent["monitored"].as_bool()) {
        (Some(false), _) | (_, Some(false)) => "unmonitored",
        (Some(true), Some(true)) => "monitored",
        _ => "unknown",
    }
}

fn air_state(item: &Value, now: u64) -> &'static str {
    let air = super::super::arr_history::dates::utc_seconds(item["airDateUtc"].as_str());
    match air {
        Some(air) if air >= 0 => {
            if air as u64 > now {
                "future"
            } else {
                "aired"
            }
        }
        _ => "unknown",
    }
}

fn assessment(
    file: &str,
    monitoring: &str,
    availability: &str,
    eligible: &str,
    waiting: &str,
) -> &'static str {
    if file == "present" {
        return "filePresent";
    }
    if file != "missing" {
        return "fileStateUnknown";
    }
    if monitoring == "unmonitored" {
        return "notMonitored";
    }
    if availability == waiting {
        return "notYetEligible";
    }
    if monitoring == "monitored" && availability == eligible {
        return "eligibleMissing";
    }
    "missingEligibilityUnknown"
}

pub(super) fn movie(item: &Value) -> Value {
    let file = state(&item["hasFile"], "present", "missing");
    let monitoring = state(&item["monitored"], "monitored", "unmonitored");
    let availability = state(&item["isAvailable"], "available", "notAvailable");
    json!({"fileState":file,"monitoringState":monitoring,"availabilityState":availability,
        "assessment":assessment(file,monitoring,availability,"available","notAvailable"),
        "downloadFailureEstablished":false,"releaseAvailabilityEstablished":false,
        "provider":"radarr","readOnly":true})
}

pub(super) fn episode(item: &Value, series: &Value, now: u64) -> Value {
    let file = state(&item["hasFile"], "present", "missing");
    let monitoring = effective_monitoring(item, series);
    let air = air_state(item, now);
    json!({"fileState":file,"monitoringState":monitoring,"airState":air,
        "assessment":assessment(file,monitoring,air,"aired","future"),
        "downloadFailureEstablished":false,"releaseAvailabilityEstablished":false,
        "provider":"sonarr","readOnly":true})
}

pub(super) fn series_counts<'a>(
    items: impl Iterator<Item = &'a Value>,
    series: &Value,
    now: u64,
) -> Value {
    let mut present = 0;
    let mut missing = 0;
    let mut unknown = 0;
    let mut no_air_date = 0;
    let mut monitored_missing = 0;
    let mut unmonitored_missing = 0;
    let mut unknown_monitoring_missing = 0;
    let mut aired_missing = 0;
    let mut future_missing = 0;
    let mut unknown_air_missing = 0;
    let mut eligible_missing = 0;
    let mut not_monitored = 0;
    let mut not_yet_eligible = 0;
    let mut unknown_eligibility = 0;
    for item in items {
        match item["hasFile"].as_bool() {
            Some(true) => present += 1,
            None => unknown += 1,
            Some(false) => {
                missing += 1;
                if item["airDateUtc"].is_null() {
                    no_air_date += 1;
                }
                match item["monitored"].as_bool() {
                    Some(true) => monitored_missing += 1,
                    Some(false) => unmonitored_missing += 1,
                    None => unknown_monitoring_missing += 1,
                }
                let air = air_state(item, now);
                match air {
                    "aired" => aired_missing += 1,
                    "future" => future_missing += 1,
                    _ => unknown_air_missing += 1,
                }
                let monitoring = effective_monitoring(item, series);
                match assessment("missing", monitoring, air, "aired", "future") {
                    "eligibleMissing" => eligible_missing += 1,
                    "notMonitored" => not_monitored += 1,
                    "notYetEligible" => not_yet_eligible += 1,
                    _ => unknown_eligibility += 1,
                }
            }
        }
    }
    json!({"present":present,"withoutFile":missing,"unknown":unknown,
        "withoutFileAndAirDate":no_air_date,
        "withoutFileMonitored":monitored_missing,"withoutFileUnmonitored":unmonitored_missing,
        "withoutFileMonitoringUnknown":unknown_monitoring_missing,
        "withoutFileAired":aired_missing,"withoutFileFuture":future_missing,
        "withoutFileAirDateUnknown":unknown_air_missing,
        "missingAssessment":{"eligibleMissing":eligible_missing,"notMonitored":not_monitored,
            "notYetEligible":not_yet_eligible,"missingEligibilityUnknown":unknown_eligibility},
        "includesUnaired":true,"scope":"allMatchingEpisodes","asOfUnixSeconds":now})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movie_missing_requires_confirmed_file_monitoring_and_availability() {
        let eligible = json!({"hasFile":false,"monitored":true,"isAvailable":true});
        assert_eq!(movie(&eligible)["assessment"], "eligibleMissing");
        assert_eq!(movie(&eligible)["downloadFailureEstablished"], false);
        assert_eq!(
            movie(&json!({"hasFile":false,"monitored":true,"isAvailable":false}))["assessment"],
            "notYetEligible"
        );
        assert_eq!(
            movie(&json!({"hasFile":false,"monitored":true}))["assessment"],
            "missingEligibilityUnknown"
        );
        assert_eq!(movie(&json!({}))["assessment"], "fileStateUnknown");
    }

    #[test]
    fn episode_requires_parent_monitoring_and_valid_utc_air_date() {
        let item = json!({"hasFile":false,"monitored":true,"airDateUtc":"2026-01-01T00:00:00Z"});
        let now = 1_767_225_600;
        let monitored = json!({"monitored":true});
        assert_eq!(
            episode(&item, &monitored, now)["assessment"],
            "eligibleMissing"
        );
        assert_eq!(
            episode(&item, &monitored, now - 1)["assessment"],
            "notYetEligible"
        );
        assert_eq!(
            episode(&item, &json!({"monitored":false}), now)["assessment"],
            "notMonitored"
        );
        assert_eq!(
            episode(&item, &Value::Null, now)["monitoringState"],
            "unknown"
        );
        for date in [
            "2026-02-30T00:00:00Z",
            "2026-01-01T-1:00:00Z",
            "2026-01-01T00:00:00+04:00",
        ] {
            let item = json!({"hasFile":false,"monitored":true,"airDateUtc":date});
            assert_eq!(episode(&item, &monitored, now)["airState"], "unknown");
        }
    }

    #[test]
    fn missing_counts_partition_all_matching_episodes_without_counting_present() {
        let rows = [
            json!({"hasFile":false,"monitored":true,"airDateUtc":"2026-01-01T00:00:00Z"}),
            json!({"hasFile":false,"monitored":true,"airDateUtc":"2027-01-01T00:00:00Z"}),
            json!({"hasFile":false,"monitored":false}),
            json!({"hasFile":false,"monitored":true}),
            json!({"hasFile":true}),
            json!({}),
        ];
        let result = series_counts(rows.iter(), &json!({"monitored":true}), 1_767_225_600);
        assert_eq!(result["withoutFile"], 4);
        assert_eq!(result["withoutFileAired"], 1);
        assert_eq!(result["withoutFileFuture"], 1);
        assert_eq!(result["withoutFileAirDateUnknown"], 2);
        assert_eq!(
            result["missingAssessment"],
            json!({"eligibleMissing":1,"notMonitored":1,"notYetEligible":1,
                "missingEligibilityUnknown":1})
        );
        assert_eq!(result["present"], 1);
        assert_eq!(result["unknown"], 1);
    }
}
