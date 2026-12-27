//! On-demand observations of a service mount, never a physical disk identifier.
use super::*;
use crate::storage::json_file::JsonFile;
use sha2::{Digest, Sha256};

const DAY: u64 = 86_400;
const MAX_GAP: u64 = 7 * DAY;
const HISTORY: usize = 8;
const MIN_POINTS: usize = 4;
const MAX_MOUNTS: usize = 3 * MAX_VOLUMES;

#[derive(Default, Deserialize, Serialize)]
struct Series {
    capacity: u64,
    points: Vec<(u64, u64)>,
}

type Samples = HashMap<String, Series>;

/// Keeps endpoint and mount information out of reports and persisted samples.
pub(super) fn key(source: &str, url: &str, path: &Value) -> Option<String> {
    let path = path.as_str().filter(|s| !s.trim().is_empty())?;
    let mut hash = Sha256::new();
    for field in [source, url, path] {
        hash.update(field.len().to_be_bytes());
        hash.update(field.as_bytes());
    }
    Some(crate::security::crypto::lower_hex(&hash.finalize()))
}

fn estimate(points: &[(u64, u64)], free: u64) -> Value {
    let Some(&(end, _)) = points.last() else {
        return json!({"status":"insufficientHistory"});
    };
    if free == 0 {
        return json!({"status":"full"});
    }
    if points.len() < MIN_POINTS {
        return json!({"status":"insufficientHistory","samples":points.len()});
    }
    let mut slowest = f64::INFINITY;
    let mut fastest = 0.0_f64;
    for pair in points.windows(2) {
        let (start, before) = pair[0];
        let (stop, after) = pair[1];
        let elapsed = stop.saturating_sub(start);
        if !(DAY..=MAX_GAP).contains(&elapsed) || after >= before {
            return json!({"status":"noConsistentDecline"});
        }
        let rate = (before - after) as f64 * DAY as f64 / elapsed as f64;
        slowest = slowest.min(rate);
        fastest = fastest.max(rate);
    }
    if fastest > 2.0 * slowest {
        return json!({"status":"variableRate"});
    }
    json!({"status":"conditional","samples":points.len(),"spanSeconds":end-points[0].0,
        "daysAtFastestRate":free as f64/fastest,"daysAtSlowestRate":free as f64/slowest})
}

fn observe(series: &mut Series, at: u64, total: u64, free: u64) -> (Value, bool) {
    if let Some(&(last, previous)) = series.points.last() {
        if at < last {
            return (json!({"status":"outOfOrder"}), false);
        }
        if series.capacity != total || at - last > MAX_GAP || free > previous {
            series.points.clear();
        } else if at - last < DAY {
            return (estimate(&series.points, free), false);
        }
    }
    series.capacity = total;
    series.points.push((at, free));
    if series.points.len() > HISTORY {
        series.points.remove(0);
    }
    (estimate(&series.points, free), true)
}

fn apply(samples: &mut Samples, source: &mut Value, keys: &[Option<String>]) -> bool {
    let Some(at) = source["receivedAtUnix"].as_u64() else {
        return false;
    };
    let Some(rows) = source["volumes"].as_array_mut() else {
        return false;
    };
    let mut counts = HashMap::new();
    for key in keys.iter().flatten() {
        *counts.entry(key).or_insert(0) += 1;
    }
    let mut changed = false;
    for row in rows {
        let index = row["ordinal"].as_u64().unwrap_or_default() as usize;
        let key = keys.get(index.saturating_sub(1)).and_then(Option::as_ref);
        let Some(id) = key.filter(|k| counts.get(*k) == Some(&1)) else {
            row["forecast"] = json!({"status":"mountUnknown"});
            continue;
        };
        let total = row["totalBytes"].as_u64().unwrap_or_default();
        let free = row["freeBytes"].as_u64().unwrap_or_default();
        let series = samples.entry(id.clone()).or_default();
        let (forecast, updated) = observe(series, at, total, free);
        row["forecast"] = forecast;
        changed |= updated;
    }
    changed
}

/// Serializes read-modify-write cycles after all network requests have finished.
pub(super) async fn enrich(c: &Shared, sources: &mut [Observation]) -> &'static str {
    let _guard = c.gateway.volume_lock.lock().await;
    let path = c.gateway.file.with_file_name("gateway-mount-samples.json");
    let file = JsonFile::<Samples>::new(path);
    let Ok(mut samples) = file.load_or_default().await else {
        return "readFailed";
    };
    let mut changed = false;
    for (source, keys) in sources {
        changed |= apply(&mut samples, source, keys);
    }
    if !changed {
        return "unchanged";
    }
    if samples.len() > MAX_MOUNTS {
        let mut ages: Vec<_> = samples
            .iter()
            .map(|(id, s)| (s.points.last().map(|p| p.0), id.clone()))
            .collect();
        ages.sort_unstable();
        for (_, id) in ages.into_iter().take(samples.len() - MAX_MOUNTS) {
            samples.remove(&id);
        }
    }
    if file.save(&samples).await.is_ok() {
        "saved"
    } else {
        "writeFailed"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_consistent_independent_samples_support_a_range() {
        let mut series = Series::default();
        for day in 1..=3 {
            let (f, _) = observe(&mut series, day * DAY, 100, 100 - day * 10);
            assert_eq!(f["status"], "insufficientHistory");
        }
        let (f, _) = observe(&mut series, 4 * DAY, 100, 60);
        assert_eq!(f["daysAtFastestRate"], 6.0);
        let (f, changed) = observe(&mut series, 4 * DAY + 1, 100, 55);
        assert!(!changed);
        assert_eq!(f["daysAtSlowestRate"], 5.5);
        assert_eq!(observe(&mut series, DAY, 100, 50).0["status"], "outOfOrder");
        observe(&mut series, 5 * DAY, 100, 75);
        assert_eq!(series.points.len(), 1);
        observe(&mut series, 6 * DAY, 200, 70);
        assert_eq!(series.points.len(), 1);
        observe(&mut series, 20 * DAY, 200, 60);
        assert_eq!(series.points.len(), 1);
    }

    #[test]
    fn full_volume_and_capacity_change_override_an_existing_trend() {
        let mut series = Series::default();
        for day in 1..=4 {
            observe(&mut series, day * DAY, 100, 100 - day * 10);
        }
        let (full, _) = observe(&mut series, 4 * DAY + 1, 100, 0);
        assert_eq!(full["status"], "full");
        assert!(full["daysAtFastestRate"].is_null());
        let (changed, _) = observe(&mut series, 4 * DAY + 2, 200, 30);
        assert_eq!(changed["status"], "insufficientHistory");
        assert_eq!(series.points.len(), 1);
    }

    #[test]
    fn unstable_or_flat_readings_do_not_predict_saturation() {
        let mut points = [(0, 100), (DAY, 90), (2 * DAY, 80), (3 * DAY, 40)];
        assert_eq!(estimate(&points, 40)["status"], "variableRate");
        points[3].1 = 80;
        assert_eq!(estimate(&points, 80)["status"], "noConsistentDecline");
        assert_eq!(estimate(&points, 0)["status"], "full");
    }

    #[test]
    fn ambiguous_mounts_never_share_history() {
        let row = json!({"totalSpace":100,"freeSpace":80,"path":"/private"});
        let id = key("radarr", "fixture", &row["path"]);
        assert_ne!(id, key("sonarr", "fixture", &row["path"]));
        let mut source = project("radarr", &[row.clone(), row]);
        let mut samples = Samples::new();
        assert!(!apply(&mut samples, &mut source, &[id.clone(), id]));
        assert!(samples.is_empty());
        assert!(!source.to_string().contains("private"));
    }

    #[tokio::test]
    async fn restart_keeps_samples_without_mount_names_or_endpoints() {
        let dir = std::env::temp_dir().join(format!("mount-history-{}", std::process::id()));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        for day in 1..=4 {
            let state = crate::router_tests::test_state(&dir);
            let row = json!({"totalSpace":100,"freeSpace":100-day*10,"path":"/private"});
            let id = key("radarr", "fixture", &row["path"]);
            let mut source = project("radarr", &[row]);
            source["receivedAtUnix"] = json!(day * DAY);
            let mut batch = [(source, vec![id])];
            assert_eq!(enrich(&state, &mut batch).await, "saved");
            let report = summarize(vec![batch[0].0.clone()]);
            assert_eq!(report["forecastAvailable"], day == 4);
        }
        let path = dir.join("gateway-mount-samples.json");
        let raw = tokio::fs::read_to_string(path).await.unwrap();
        assert!(!raw.contains("private"));
        assert!(!raw.contains("fixture"));
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }
}
