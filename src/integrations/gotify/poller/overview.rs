//! Local ARR delivery evidence only. Never probe a server or expose message contents.
use super::*;
use crate::notification_delivery::DeliveryLedger;

// ARR stores a source-local history ID in added_at. It is never a Unix timestamp.
fn history(ledger: &DeliveryLedger) -> Value {
    let mut result = json!({"order":"descendingSourceEventId","completeHistoryEstablished":false});
    for source in ["radarr", "sonarr", "lidarr"] {
        let prefix = format!("{source}:");
        let mut rows = Vec::new();
        for (key, record) in &ledger.records {
            let Some(suffix) = key.strip_prefix(&prefix) else {
                continue;
            };
            let id = record.added_at;
            if id == 0 || suffix.parse::<u64>().ok() != Some(id) {
                continue;
            }
            let status = match record.outcome {
                DeliveryOutcome::Confirmed => "serverAccepted",
                DeliveryOutcome::Failed => "failed",
                DeliveryOutcome::Uncertain | DeliveryOutcome::Sending => "uncertain",
                DeliveryOutcome::Pending => "pending",
            };
            rows.push((id, status));
        }
        rows.sort_unstable_by_key(|row| std::cmp::Reverse(row.0));
        let retained = rows.len();
        let accepted = rows.iter().filter(|row| row.1 == "serverAccepted").count();
        let truncated = retained > 25;
        let outcomes: Vec<_> = rows.into_iter().take(25).map(|row| row.1).collect();
        result[source] = json!({"outcomes":outcomes,"truncated":truncated,
            "retainedEvents":retained,"serverAcceptedEvents":accepted});
    }
    result
}

fn sources(report: &Value) -> Value {
    let mut result = json!({});
    for name in ["radarr", "sonarr", "lidarr"] {
        let row = &report["collectorSources"][name];
        let status = match row["status"].as_str() {
            Some("completed") => "completed",
            Some("error") => "error",
            Some("disabled") => "disabled",
            Some("not_started") => "not_started",
            Some("unavailable") => "unavailable",
            _ => "unknown",
        };
        result[name] = json!({"status":status,"consecutiveErrors":row["consecutiveErrors"].as_u64(),
            "lastSuccessUnix":row["lastSuccessUnix"].as_u64(),
            "lastAttemptUnix":row["lastAttemptUnix"].as_u64().filter(|n| *n>0)});
    }
    result
}

/// Reports the same retained ledger as the administrator view, without identifiers or free text.
pub(crate) async fn gateway_delivery(c: Shared) -> Value {
    let configured = c.gotify.read().await.is_some();
    let result = tokio::time::timeout(Duration::from_secs(8), delivery_snapshot(c)).await;
    let (report, ledger, enabled) = match result {
        Ok(Ok(snapshot)) => snapshot,
        other => {
            let reason = if other.is_err() { "timeout" } else { "storage" };
            return json!({"availability":"unavailable","configured":configured,
                "reason":reason,"counts":null,"readOnly":true});
        }
    };
    let empty = ledger.records.is_empty();
    json!({"availability":if empty {"partial"} else {"confirmed"},"configured":configured,"enabled":enabled,
        "emptyLedger":empty,"scope":"retainedArrEvents","readOnly":true,"deviceDeliveryVerified":false,
        "collector":report["collector"],"sources":sources(&report),
        "counts":{"serverAccepted":report["confirmed"],"failed":report["failed"],
            "uncertain":report["uncertain"],"pending":report["pending"]},
        "history":history(&ledger)})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notification_delivery::DeliveryRecord;

    #[test]
    fn history_orders_numeric_ids_per_source_without_turning_them_into_dates() {
        let mut ledger = DeliveryLedger::default();
        for id in 1..=26 {
            let record = DeliveryRecord {
                added_at: id,
                outcome: DeliveryOutcome::Sending,
            };
            ledger.records.insert(format!("radarr:{id}"), record);
        }
        ledger.records.get_mut("radarr:26").unwrap().outcome = DeliveryOutcome::Confirmed;
        let report = history(&ledger);
        let rows = &report["radarr"]["outcomes"];
        assert_eq!(rows.as_array().unwrap().len(), 25);
        assert_eq!(rows[0], "serverAccepted");
        assert_eq!(rows[1], "uncertain");
        assert_eq!(report["radarr"]["truncated"], true);
        assert_eq!(report["radarr"]["retainedEvents"], 26);
        assert_eq!(report["radarr"]["serverAcceptedEvents"], 1);
        assert_eq!(report["sonarr"]["outcomes"], json!([]));
        assert!(!report.to_string().contains("radarr:26"));
        assert!(!report.to_string().contains("Unix"));
    }

    #[test]
    fn collector_diagnostics_never_include_free_text() {
        let report = sources(&json!({"collectorSources":{
            "radarr":{"status":"error","consecutiveErrors":2,"lastError":"private"},
            "sonarr":{"status":"private"}
        }}));
        assert_eq!(report["radarr"]["consecutiveErrors"], 2);
        assert_eq!(report["sonarr"]["status"], "unknown");
        assert!(!report.to_string().contains("private"));
    }
}
