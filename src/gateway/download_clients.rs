//! Native client observations. Only safe DSM display names and allowlisted metrics leave this module.
use super::*;
use crate::downloads::canonical_hash;
use std::collections::HashMap;
use tokio::time::timeout;

#[path = "download_telemetry.rs"]
mod telemetry;

const LIMIT: usize = 25;

fn number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

fn display_name(title: &Value) -> Option<&str> {
    let name = title.as_str()?.trim();
    let safe = |ch: char| ch.is_alphanumeric() || " ._-()[]+,'&!".contains(ch);
    (!name.is_empty() && name.len() <= 255 && name.chars().all(safe)).then_some(name)
}

fn station_task(item: &Value) -> Value {
    let transfer = &item["additional"]["transfer"];
    let size = number(&item["size"]);
    let downloaded = number(&transfer["size_downloaded"]);
    let progress = match (size, downloaded) {
        (Some(n), Some(done)) if n > 0 && done <= n => Some(100.0 * done as f64 / n as f64),
        _ => None,
    };
    let provider_status = item["status"].as_str();
    let speed = number(&transfer["speed_download"]);
    let estimated_seconds = match (provider_status, size, downloaded, speed) {
        (Some("downloading"), Some(total), Some(done), Some(rate)) => total
            .checked_sub(done)
            .filter(|remaining| *remaining > 0 && rate > 0)
            .map(|remaining| remaining.div_ceil(rate)),
        _ => None,
    };
    let status = match provider_status {
        Some("downloading" | "finishing" | "extracting" | "hash_checking") => "active",
        Some("waiting" | "filehosting_waiting") => "waiting",
        Some("finished") => "finished",
        Some("seeding") => "seeding",
        Some("paused") => "paused",
        Some("error") => "error",
        _ => "unknown",
    };
    let detail = item["status_extra"]["error_detail"].as_str();
    let reason = match (status, detail) {
        ("error", Some("disk_full" | "invalid_destination" | "file_not_found")) => detail,
        ("error", Some("connection_failed" | "authentication_failed" | "timeout")) => detail,
        ("error", _) => Some("unknown"),
        _ => None,
    };
    json!({"state":status,"title":display_name(&item["title"]),"hasError":(status != "unknown").then_some(status == "error"),
        "telemetry":telemetry::transfer(size, downloaded, speed),
        "errorReason":reason,
        "sizeBytes":size,"downloadedBytes":downloaded,
        "progressPercent":progress,"speedBytesPerSecond":speed,
        "estimatedSecondsRemaining":estimated_seconds})
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
enum StationMatch {
    NoSharedIdentifier,
    IncompleteEvidence,
    AmbiguousOrMissingId,
    ProbableTitleAndSize,
}

fn signature(row: &Value) -> Option<(&str, u64)> {
    // ARR serializes byte counts as doubles. Avoid rounded or fractional comparisons.
    const EXACT_LIMIT: u64 = 1 << f64::MANTISSA_DIGITS;
    let title = row["title"].as_str()?.trim();
    let size = &row["size"];
    let bytes = size.as_f64().or_else(|| number(size).map(|n| n as f64))?;
    if title.is_empty() {
        return None;
    }
    if bytes.fract() != 0.0 || bytes <= 0.0 || bytes >= EXACT_LIMIT as f64 {
        return None;
    }
    Some((title, bytes as u64))
}

fn station_candidate(source: &Value, row: &Value) -> Option<Value> {
    let client = row["downloadClient"].as_str()?.trim().to_ascii_lowercase();
    match client.as_str() {
        "download station" | "downloadstation" | "synology download station" => {}
        _ => return None,
    }
    let (field, kind) = match source.as_str()? {
        "sonarr" => ("seriesId", "series"),
        "radarr" => ("movieId", "movie"),
        _ => return None,
    };
    let id = row[field].as_u64().filter(|n| *n > 0)?;
    Some(json!({"source":source,"kind":kind,"id":id}))
}

fn complete_sources(sources: &[Value]) -> bool {
    !sources.is_empty()
        && sources.iter().all(|q| {
            q["availability"] == "unconfigured"
                || (q["availability"] == "ok" && q["items"].is_array())
        })
}

fn station_tasks(rows: &[Value], queues: &Value, complete: bool) -> Vec<Value> {
    let sources = queues.as_array().map(Vec::as_slice).unwrap_or_default();
    let usable = complete && complete_sources(sources);
    let mut index = HashMap::new();
    for queue in sources {
        for row in queue["items"].as_array().into_iter().flatten() {
            if let Some(key) = signature(row) {
                index
                    .entry(key)
                    .and_modify(|candidate| *candidate = None)
                    .or_insert_with(|| station_candidate(&queue["source"], row));
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    for key in rows.iter().filter_map(signature) {
        if !seen.insert(key) {
            index.insert(key, None);
        }
    }
    let mut result = Vec::new();
    for row in rows.iter().take(LIMIT) {
        let mut task = station_task(row);
        let status = match signature(row).and_then(|key| index.get(&key)) {
            _ if !usable => StationMatch::IncompleteEvidence,
            Some(Some(media)) => {
                task["candidateMedia"] = media.clone();
                StationMatch::ProbableTitleAndSize
            }
            Some(None) => StationMatch::AmbiguousOrMissingId,
            None => StationMatch::NoSharedIdentifier,
        };
        task["match"] = json!(status);
        result.push(task);
    }
    result
}

fn evidence(queues: &Value) -> HashMap<String, Value> {
    let mut index = HashMap::new();
    for queue in queues.as_array().into_iter().flatten() {
        let source = &queue["source"];
        for row in queue["items"].as_array().into_iter().flatten() {
            let Some(key) = row["downloadId"].as_str().and_then(canonical_hash) else {
                continue;
            };
            let (field, kind) = if source == "sonarr" {
                ("seriesId", "series")
            } else {
                ("movieId", "movie")
            };
            let id = row[field].as_u64().filter(|n| *n > 0);
            let media = id.map(|id| json!({"source":source,"kind":kind,"id":id}));
            index
                .entry(key)
                .and_modify(|v| *v = Value::Null)
                .or_insert(media.unwrap_or(Value::Null));
        }
    }
    index
}

fn torrents(rows: &[Value], queues: &Value) -> Vec<Value> {
    let sources = queues.as_array().map(Vec::as_slice).unwrap_or_default();
    let complete = complete_sources(sources);
    let mut index = evidence(queues);
    let mut seen = std::collections::HashSet::new();
    for row in rows {
        let Some(key) = row["hash"].as_str().and_then(canonical_hash) else {
            continue;
        };
        if !seen.insert(key.clone()) {
            index.insert(key, Value::Null);
        }
    }
    let mut result = Vec::new();
    for row in rows.iter().take(LIMIT) {
        let hash = row["hash"].as_str().and_then(canonical_hash);
        let media = hash.as_ref().and_then(|key| index.get(key));
        let status = match media {
            Some(Value::Null) => "ambiguousOrMissingId",
            Some(_) if !complete => "incompleteEvidence",
            Some(_) => "uniqueObservedHash",
            None => "unverified",
        };
        result.push(json!({"state":row["state"],"telemetry":telemetry::rdt(row),
            "sizeBytes":row["sizeBytes"],
            "progressScope":"debridProvider","downloadedBytes":row["localTransfer"]["downloadedBytes"],
            "estimatedSecondsRemaining":row["localTransfer"]["estimatedSecondsRemaining"],
            "localTransfer":row["localTransfer"],"localCoverage":row["localCoverage"],
            "speedScope":"debridProvider","downloadedBytesScope":"local","etaScope":"local",
            "progressPercent":row["providerProgressPercent"],"hasError":row["hasError"],
            "speedBytesPerSecond":row["providerSpeedBytesPerSecond"],
            "match":status,"media":media.filter(|_| complete)}));
    }
    result
}

async fn rdt(c: &Shared) -> Value {
    let settings = c.rdt.read().await.clone();
    match crate::rdt::read_summaries(c, settings).await {
        Ok(Some(items)) => json!({"state":"ok","items":items}),
        Ok(None) => json!({"state":"unconfigured"}),
        Err(_) => json!({"state":"unavailable"}),
    }
}

fn client(name: &str, data: &Value, queues: &Value) -> Value {
    let readable = data["state"] == "ok" || data["state"] == "partial";
    let Some(rows) = data["items"].as_array().filter(|_| readable) else {
        return json!({"client":name,"availability":data["state"],"observed":null,"items":[]});
    };
    let items = if name == "rdt" {
        torrents(rows, queues)
    } else {
        station_tasks(rows, queues, data["state"] == "ok")
    };
    json!({"client":name,"availability":data["state"],"observed":rows.len(),
        "truncated":rows.len()>LIMIT || data["state"]=="partial","items":items,
        "assistantControls": {"pause":false,"resume":false,"cancel":false}})
}

pub(super) async fn read(c: Shared) -> Value {
    let (queues, native, station) = tokio::join!(
        crate::downloads::observed::read(&c, READ_TIMEOUT),
        timeout(READ_TIMEOUT, rdt(&c)),
        timeout(
            READ_TIMEOUT,
            crate::downloads::download_station::snapshot(&c)
        )
    );
    let (queues, global) = queues;
    let native = native.unwrap_or_else(|_| json!({"state":"timeout"}));
    let station = station
        .map(|data| json!(data))
        .unwrap_or_else(|_| json!({"state":"timeout"}));
    let mut report = queue_projection(&queues);
    report["globalQueue"] = global;
    report["clients"] = json!([
        client("rdt", &native, &queues),
        client("downloadStation", &station, &queues)
    ]);
    report["queueAvailability"] = report["availability"].clone();
    let available = |v: &Value| v["state"] == "ok" || v["state"] == "partial";
    let missing = |v: &Value| v["state"] != "ok" && v["state"] != "unconfigured";
    let any_client = available(&native) || available(&station);
    let incomplete = missing(&native) || missing(&station);
    match report["availability"].as_str() {
        Some("unavailable") if any_client => report["availability"] = json!("partial"),
        Some("confirmed") if incomplete => report["availability"] = json!("partial"),
        _ => {}
    }
    report["doNotSum"] = json!(true);
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_unique_observed_hashes_support_a_media_link() {
        let hash = "a".repeat(40);
        let item = json!({"hash":hash,"title":"private","torrentId":"private"});
        let row = json!({"downloadId":hash.to_uppercase(),"movieId":42});
        let queues = json!([{"source":"radarr","availability":"ok","items":[row]}]);
        let result = torrents(std::slice::from_ref(&item), &queues);
        assert_eq!(result[0]["media"]["id"], 42);
        assert_eq!(result[0]["progressScope"], "debridProvider");
        assert!(result[0]["downloadedBytes"].is_null());
        assert!(result[0]["estimatedSecondsRemaining"].is_null());
        assert!(!json!(result).to_string().contains("private"));
        assert!(!json!(result).to_string().contains(&hash));
        let partial = json!([{"source":"radarr","availability":"partial","items":[row]}]);
        let result = torrents(std::slice::from_ref(&item), &partial);
        assert_eq!(result[0]["match"], "incompleteEvidence");
        assert!(result[0]["media"].is_null());
        let duplicates = vec![item.clone(); LIMIT + 1];
        let result = torrents(&duplicates, &queues);
        assert_eq!(result.len(), LIMIT);
        assert!(result[0]["media"].is_null());
        let ambiguous = json!([{"source":"radarr","items":[row,row]}]);
        assert!(torrents(&[item], &ambiguous)[0]["media"].is_null());
    }

    #[test]
    fn station_suggests_only_a_unique_candidate_and_shows_safe_titles() {
        let task = json!({"title":"private","size":"50"});
        let row = json!({"title":"private","size":50.0,"seriesId":7,
            "downloadClient":"Download Station"});
        let mut queues = json!([{"source":"sonarr","availability":"ok","items":[row]}]);
        let rows = std::slice::from_ref(&task);
        let result = station_tasks(rows, &queues, true);
        assert_eq!(result[0]["match"], "probableTitleAndSize");
        assert_eq!(result[0]["candidateMedia"]["id"], 7);
        assert!(result[0]["media"].is_null());
        assert_eq!(result[0]["title"], "private");
        let duplicates = vec![task.clone(); LIMIT + 1];
        let result = station_tasks(&duplicates, &queues, true);
        assert_eq!(result.len(), LIMIT);
        assert_eq!(result[0]["match"], "ambiguousOrMissingId");
        queues[0]["items"] = json!([row, row]);
        let result = station_tasks(rows, &queues, true);
        assert!(result[0]["candidateMedia"].is_null());
    }

    #[test]
    fn station_rejects_partial_reads_and_conflicting_evidence() {
        let rows = [json!({"title":"sample","size":50})];
        let mut row = json!({"title":"sample","size":50,"movieId":1,
            "downloadClient":"DownloadStation"});
        let mut queues = json!([{"source":"radarr","availability":"ok","items":[row]}]);
        let result = station_tasks(&rows, &queues, false);
        assert_eq!(result[0]["match"], "incompleteEvidence");
        queues[0]["availability"] = json!("partial");
        let result = station_tasks(&rows, &queues, true);
        assert!(result[0]["candidateMedia"].is_null());
        queues[0]["availability"] = json!("ok");
        for size in [json!(51), json!(50.5), json!(null), json!("invalid")] {
            queues[0]["items"][0]["size"] = size;
            let result = station_tasks(&rows, &queues, true);
            assert!(result[0]["candidateMedia"].is_null());
        }
        row["downloadClient"] = json!("other");
        queues[0]["items"] = json!([row]);
        let result = station_tasks(&rows, &queues, true);
        assert!(result[0]["candidateMedia"].is_null());
    }

    #[test]
    fn station_is_read_only_and_redacts_direct_links_and_raw_errors() {
        let mut row = json!({"title":"Demo 01.mkv","status":"error","taskRef":"private",
            "status_extra":{"error_detail":"disk_full"}});
        assert_eq!(station_task(&row)["errorReason"], "disk_full");
        row["status_extra"]["error_detail"] = json!("private");
        for name in ["https://example.invalid/private", "key=private", "/private"] {
            row["title"] = json!(name);
            let data = json!({"state":"ok","items":[row]});
            let report = client("downloadStation", &data, &Value::Null);
            assert_eq!(report["assistantControls"]["pause"], false);
            assert_eq!(report["items"][0]["errorReason"], "unknown");
            assert!(report["items"][0]["title"].is_null());
            assert!(!report.to_string().contains("private"));
        }
    }

    #[test]
    fn station_estimates_remaining_time_only_during_observed_transfer() {
        let mut task = json!({
            "status": "downloading",
            "size": "50",
            "additional": {"transfer": {"size_downloaded": "25", "speed_download": 6}}
        });
        let result = station_task(&task);
        assert_eq!(result["downloadedBytes"], 25);
        assert_eq!(result["estimatedSecondsRemaining"], 5);

        task["status"] = json!("paused");
        assert!(station_task(&task)["estimatedSecondsRemaining"].is_null());
        task["status"] = json!("downloading");
        task["additional"]["transfer"]["speed_download"] = json!(0);
        assert!(station_task(&task)["estimatedSecondsRemaining"].is_null());
        task["additional"]["transfer"] = json!({"speed_download": 6});
        let result = station_task(&task);
        assert!(result["downloadedBytes"].is_null());
        assert!(result["estimatedSecondsRemaining"].is_null());
    }

    #[test]
    fn station_omits_destinations_and_never_uses_titles_as_identifiers() {
        let data = json!({"state":"partial","destinations":["private"],"items":[
            {"title":"/private","status":"private","size":"50",
                "additional":{"transfer":{"size_downloaded":"25"}}}
        ]});
        let result = client("downloadStation", &data, &Value::Null);
        assert_eq!(result["items"][0]["progressPercent"], 50.0);
        assert_eq!(result["items"][0]["state"], "unknown");
        assert_eq!(result["truncated"], true);
        assert!(!result.to_string().contains("private"));
        let failed = json!({"state":"unavailable","items":[]});
        assert!(client("downloadStation", &failed, &Value::Null)["observed"].is_null());
    }
}
