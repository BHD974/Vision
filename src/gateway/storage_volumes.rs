//! Read-only capacity samples. ARR mount labels and paths stay private.
use super::*;
use crate::arr_client::{ArrClient, ReadErrors};
use crate::models::RadarrSettings;
use std::time::{SystemTime, UNIX_EPOCH};

#[path = "storage_trends.rs"]
mod trends;

const MAX_VOLUMES: usize = 128;
type Observation = (Value, Vec<Option<String>>);

const ERRORS: ReadErrors = ReadErrors {
    transport: "Service inaccessible",
    status: "Mesure refusée",
    json: "Mesure invalide",
};

async fn sample(
    c: &Shared,
    source: &str,
    settings: Option<RadarrSettings>,
    endpoint: &str,
) -> Observation {
    let unavailable = |status: &str| {
        let report = json!({"source":source,"availability":status});
        (report, Vec::new())
    };
    let Some(settings) = settings else {
        return unavailable("notConfigured");
    };
    let request = async {
        let client = ArrClient::new(&settings, c.network_policy).await?;
        client.get_json::<Vec<Value>>(endpoint, ERRORS).await
    };
    match tokio::time::timeout(READ_TIMEOUT, request).await {
        Ok(Ok(rows)) => {
            let keys = rows
                .iter()
                .take(MAX_VOLUMES)
                .map(|row| trends::key(source, &settings.url, &row["path"]))
                .collect();
            (project(source, &rows), keys)
        }
        Ok(Err(_)) => unavailable("unavailable"),
        Err(_) => unavailable("timeout"),
    }
}

fn project(source: &str, rows: &[Value]) -> Value {
    let mut volumes = Vec::new();
    for (index, row) in rows.iter().take(MAX_VOLUMES).enumerate() {
        let Some(total) = row["totalSpace"].as_u64().filter(|n| *n > 0) else {
            continue;
        };
        let Some(free) = row["freeSpace"].as_u64().filter(|n| *n <= total) else {
            continue;
        };
        volumes.push(json!({"source":source,"ordinal":index+1,"totalBytes":total,
            "freeBytes":free,"usedBytes":total-free,"freePercent":100.0*free as f64/total as f64,
            "full":free==0}));
    }
    let at = SystemTime::now().duration_since(UNIX_EPOCH).ok();
    let status = if volumes.is_empty() {
        "unavailable"
    } else if volumes.len() < rows.len() {
        "partial"
    } else {
        "confirmed"
    };
    json!({"source":source,"availability":status,"receivedAtUnix":at.map(|t| t.as_secs()),
        "skipped":rows.len()-volumes.len(),"volumes":volumes})
}

fn summarize(mut sources: Vec<Value>) -> Value {
    let mut counts = HashMap::new();
    let mut count = 0;
    let mut pairs = HashMap::new();
    let mut forecast = false;
    let pair = |v: &Value| (v["totalBytes"].as_u64(), v["freeBytes"].as_u64());
    for source in &sources {
        if let Some(rows) = source["volumes"].as_array() {
            for row in rows {
                *counts.entry(row["totalBytes"].as_u64()).or_insert(0) += 1;
                *pairs.entry(pair(row)).or_insert(0) += 1;
                forecast |= row["forecast"]["status"] == "conditional";
                count += 1;
            }
        }
    }
    for source in &mut sources {
        if let Some(rows) = source["volumes"].as_array_mut() {
            for row in rows {
                row["sameReadingElsewhere"] = json!(pairs[&pair(row)] > 1);
                row["sameCapacityElsewhere"] = json!(counts[&row["totalBytes"].as_u64()] > 1);
            }
        }
    }
    json!({"sources":sources,"volumeCount":count,"countScope":"observations",
        "sharedVolumeIdentity":"unknown","aggregateBytes":null,"doNotSum":true,
        "forecastAvailable":forecast,"forecastScope":"serviceMount","freshness":"responseReceiptOnly"})
}

/// Reads independent capacity reports without summing potential aliases.
pub(super) async fn read(c: &Shared) -> Value {
    let radarr = c.settings.read().await.clone();
    let sonarr = c.sonarr.read().await.clone();
    let lidarr = c.lidarr.read().await.clone();
    let (films, series, music) = tokio::join!(
        sample(c, "radarr", radarr, "/api/v3/diskspace"),
        sample(c, "sonarr", sonarr, "/api/v3/diskspace"),
        sample(c, "lidarr", lidarr, "/api/v1/diskspace"),
    );
    let mut sources = [films, series, music];
    let status = trends::enrich(c, &mut sources).await;
    let mut report = summarize(sources.into_iter().map(|(value, _)| value).collect());
    report["historyStorage"] = json!(status);
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_samples_and_preserves_full_disks() {
        let data = [
            json!({"totalSpace":100,"freeSpace":0,"path":"private","label":"private"}),
            json!({"totalSpace":100,"freeSpace":101}),
            json!({"totalSpace":100,"freeSpace":-1}),
            json!({"totalSpace":0,"freeSpace":0}),
            json!({"totalSpace":100}),
        ];
        let result = project("radarr", &data);
        assert_eq!(result["availability"], "partial");
        assert_eq!(result["skipped"], 4);
        assert_eq!(result["volumes"][0]["usedBytes"], 100);
        assert_eq!(result["volumes"][0]["full"], true);
        assert!(!result.to_string().contains("private"));
    }

    #[test]
    fn equal_capacities_do_not_prove_shared_identity_or_produce_totals() {
        let a = project("radarr", &[json!({"totalSpace":100,"freeSpace":20})]);
        let b = project("sonarr", &[json!({"totalSpace":100,"freeSpace":21})]);
        let report = summarize(vec![a, b, project("lidarr", &[])]);
        let first = &report["sources"][0]["volumes"][0];
        assert_eq!(first["sameCapacityElsewhere"], true);
        assert_eq!(first["freePercent"], 20.0);
        assert_eq!(report["volumeCount"], 2);
        assert_eq!(report["sharedVolumeIdentity"], "unknown");
        assert!(report["aggregateBytes"].is_null());
    }

    #[tokio::test]
    async fn identical_arr_readings_are_hints_not_physical_totals() {
        use axum::{routing::get, Router};

        let app = Router::new().route(
            "/api/v3/diskspace",
            get(|| async {
                let row = json!({"path":"/private","totalSpace":100,"freeSpace":20});
                Json(vec![row])
            }),
        );
        let (url, task) = crate::router_tests::test_server(app).await;
        let dir = std::env::temp_dir().join(format!("mount-http-{}", std::process::id()));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let state = crate::router_tests::test_state(&dir);
        let settings = RadarrSettings {
            url,
            api_key: "test-token".into(),
        };
        *state.settings.write().await = Some(settings.clone());
        *state.sonarr.write().await = Some(settings);
        let report = read(&state).await;
        let volume = &report["sources"][0]["volumes"][0];
        assert_eq!(volume["sameReadingElsewhere"], true);
        assert_eq!(report["sources"][2]["availability"], "notConfigured");
        assert_eq!(report["sharedVolumeIdentity"], "unknown");
        assert!(report["aggregateBytes"].is_null());
        assert_eq!(report["forecastAvailable"], false);
        assert!(!report.to_string().contains("private"));
        task.abort();
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }
}
