//! Conservative capacity evidence from an existing, current scheduled sample.
use super::*;

const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;
const MAX_SHARES: usize = 128;
const FRESHNESS_GRACE: u64 = 120;

/// Internal classification; the connection revision is never sent to Gotify.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CapacityEvidence {
    Low(String, u64),
    Healthy(String, u64),
    Unknown,
}

fn low(total: u64, free: u64, threshold: u64) -> Option<bool> {
    if total == 0 || total > MAX_SAFE_INTEGER || free > total {
        return None;
    }
    Some(free * 100 <= total * threshold)
}

fn classify(source: Source, report: &Value, binding: &str, threshold: u64) -> CapacityEvidence {
    if report["state"] != "measured" {
        return CapacityEvidence::Unknown;
    }
    let low_evidence = || CapacityEvidence::Low(binding.to_owned(), threshold);
    let healthy = || CapacityEvidence::Healthy(binding.to_owned(), threshold);
    match source {
        Source::Dsm | Source::Truenas => {
            let pools = matches!(source, Source::Truenas);
            let data = &report["data"];
            let Some(rows) = (if pools { data } else { &data["shares"] }).as_array() else {
                return CapacityEvidence::Unknown;
            };
            if rows.is_empty() || rows.len() > MAX_SHARES {
                return CapacityEvidence::Unknown;
            }
            let mut complete = pools || data["total"].as_u64() == Some(rows.len() as u64);
            for row in rows {
                let volume = &row["additional"]["volume_status"];
                let (size, free) = if pools {
                    (&row["size"], &row["free"])
                } else {
                    (&volume["totalspace"], &volume["freespace"])
                };
                match size
                    .as_u64()
                    .zip(free.as_u64())
                    .and_then(|(total, free)| low(total, free, threshold))
                {
                    Some(true) => return low_evidence(),
                    Some(false) => {}
                    None => complete = false,
                }
            }
            if complete {
                healthy()
            } else {
                CapacityEvidence::Unknown
            }
        }
        Source::Unraid => {
            let size = &report["data"]["array"]["capacity"]["kilobytes"];
            let number = |value: &Value| value.as_str()?.parse::<u64>().ok();
            match number(&size["total"])
                .zip(number(&size["free"]))
                .and_then(|(total, free)| low(total, free, threshold))
            {
                Some(true) => low_evidence(),
                Some(false) => healthy(),
                None => CapacityEvidence::Unknown,
            }
        }
    }
}

async fn evidence(
    c: &Shared,
    source: Source,
    slot: &Slot,
    interval: u64,
    threshold: u64,
    now: u64,
) -> CapacityEvidence {
    let (Some(expected), Some(report), Some(attempt)) = (
        slot.binding.as_deref(),
        slot.report.as_ref(),
        slot.last_attempt,
    ) else {
        return CapacityEvidence::Unknown;
    };
    let Some(observed) = report["observedAt"].as_u64() else {
        return CapacityEvidence::Unknown;
    };
    if observed < attempt
        || observed == 0
        || now
            .checked_sub(observed)
            .is_none_or(|age| age > interval + FRESHNESS_GRACE)
        || !matches!(
            matches_binding(c, source.settings(), expected).await,
            Ok(true)
        )
    {
        return CapacityEvidence::Unknown;
    }
    classify(source, report, expected, threshold)
}

/// Reads local, fresh, connection-bound evidence without contacting a NAS.
pub(crate) async fn capacity_evidence(
    c: &Shared,
    now: u64,
) -> [(&'static str, CapacityEvidence); 3] {
    let _guard = c.nas_monitor_lock.lock().await;
    let Ok(plan) = load(c).await else {
        return [
            ("Synology DSM", CapacityEvidence::Unknown),
            ("Unraid", CapacityEvidence::Unknown),
            ("TrueNAS", CapacityEvidence::Unknown),
        ];
    };
    if !plan.alerts.enabled {
        return [
            ("Synology DSM", CapacityEvidence::Unknown),
            ("Unraid", CapacityEvidence::Unknown),
            ("TrueNAS", CapacityEvidence::Unknown),
        ];
    }
    [
        (
            "Synology DSM",
            evidence(
                c,
                Source::Dsm,
                &plan.dsm,
                plan.interval_seconds,
                plan.alerts.threshold_percent,
                now,
            )
            .await,
        ),
        (
            "Unraid",
            evidence(
                c,
                Source::Unraid,
                &plan.unraid,
                plan.interval_seconds,
                plan.alerts.threshold_percent,
                now,
            )
            .await,
        ),
        (
            "TrueNAS",
            evidence(
                c,
                Source::Truenas,
                &plan.truenas,
                plan.interval_seconds,
                plan.alerts.threshold_percent,
                now,
            )
            .await,
        ),
    ]
}

#[test]
fn capacity_alerts_require_measured_rows_and_full_coverage_for_recovery() {
    let row = |free| json!({"additional":{"volume_status":{"totalspace":100,"freespace":free}}});
    let report =
        |total, rows: Vec<Value>| json!({"state":"measured","data":{"total":total,"shares":rows}});
    let classify_dsm = |value| classify(Source::Dsm, &value, "fixture", 10);
    assert_eq!(
        classify_dsm(report(3, vec![row(10), Value::Null])),
        CapacityEvidence::Low("fixture".into(), 10)
    );
    assert_eq!(
        classify_dsm(report(3, vec![row(11), Value::Null])),
        CapacityEvidence::Unknown
    );
    assert_eq!(
        classify_dsm(report(1, vec![row(11)])),
        CapacityEvidence::Healthy("fixture".into(), 10)
    );
    assert_eq!(
        classify_dsm(report(1, vec![row(101)])),
        CapacityEvidence::Unknown
    );
    let array = |free| json!({"state":"measured","data":{"array":{"capacity":{"kilobytes":{"total":"100","free":free}}}}});
    assert_eq!(
        classify(Source::Unraid, &array("0"), "fixture", 10),
        CapacityEvidence::Low("fixture".into(), 10)
    );
    assert_eq!(
        classify(Source::Unraid, &array("11"), "fixture", 10),
        CapacityEvidence::Healthy("fixture".into(), 10)
    );
    assert_eq!(
        classify(Source::Unraid, &array("20"), "fixture", 25),
        CapacityEvidence::Low("fixture".into(), 25)
    );
    assert_eq!(
        classify(Source::Unraid, &json!({"state":"busy"}), "fixture", 10),
        CapacityEvidence::Unknown
    );
}

#[test]
fn truenas_capacity_requires_valid_pool_evidence() {
    let report = json!({"state":"measured","data":[{"size":100,"free":9}]});
    assert_eq!(
        classify(Source::Truenas, &report, "test", 10),
        CapacityEvidence::Low("test".into(), 10)
    );
}
