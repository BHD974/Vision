use super::catalog::sessions;
use super::client::{probe, read};
use super::*;

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Observations {
    pub(super) samples: u64,
    pub(super) playing_samples: u64,
    pub(super) modes: std::collections::BTreeMap<String, u64>,
    pub(super) last_sample: u64,
    #[serde(default)]
    window_start: u64,
    #[serde(default)]
    observed_play_seconds: u64,
    #[serde(default)]
    users: std::collections::BTreeMap<String, u64>,
    #[serde(default)]
    stable_users: std::collections::BTreeMap<String, (String, u64)>,
    #[serde(default)]
    stable_media: std::collections::BTreeMap<String, (String, u64)>,
    #[serde(default)]
    media: std::collections::BTreeMap<String, u64>,
}
async fn load_observations(path: &std::path::Path) -> std::io::Result<Observations> {
    if let Ok(meta) = tokio::fs::metadata(path).await {
        if meta.len() > 4 * 1024 * 1024 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Plex statistics too large",
            ));
        }
    }
    match tokio::fs::read(path).await {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Observations::default()),
        Err(e) => Err(e),
    }
}
pub(super) fn count_label(map: &mut std::collections::BTreeMap<String, u64>, label: Option<&str>) {
    let Some(label) = label.filter(|v| !v.is_empty() && v.len() <= 256) else {
        return;
    };
    if map.len() >= 2048 && !map.contains_key(label) {
        return;
    }
    let n = map.entry(label.to_owned()).or_default();
    *n = n.saturating_add(1);
}
fn count_identity(
    map: &mut std::collections::BTreeMap<String, (String, u64)>,
    id: &Value,
    label: Option<&str>,
) {
    let Some(id) = id.as_u64().map(|n| n.to_string()).or_else(|| {
        id.as_str()
            .filter(|s| !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| b.is_ascii_digit()))
            .map(str::to_owned)
    }) else {
        return;
    };
    let Some(label) = label.filter(|s| !s.is_empty() && s.len() <= 256) else {
        return;
    };
    if map.len() >= 2048 && !map.contains_key(&id) {
        return;
    }
    let entry = map.entry(id).or_insert((label.to_owned(), 0));
    entry.0 = label.to_owned();
    entry.1 = entry.1.saturating_add(1);
}
fn record_identities(stats: &mut Observations, raw: &Value) {
    for v in raw
        .pointer("/MediaContainer/Metadata")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if v.pointer("/Player/state").and_then(Value::as_str) != Some("playing") {
            continue;
        }
        count_identity(
            &mut stats.stable_users,
            v.pointer("/User/id").unwrap_or(&Value::Null),
            v.pointer("/User/title").and_then(Value::as_str),
        );
        let label = match (v["grandparentTitle"].as_str(), v["title"].as_str()) {
            (Some(series), Some(title)) => Some(format!("{} · {}", series, title)),
            (_, Some(title)) => Some(title.to_owned()),
            _ => None,
        };
        count_identity(&mut stats.stable_media, &v["ratingKey"], label.as_deref());
    }
}
#[test]
fn stable_identity_keeps_renames_and_separates_namesakes() {
    let mut m = std::collections::BTreeMap::new();
    count_identity(&mut m, &json!(1), Some("A"));
    count_identity(&mut m, &json!("1"), Some("B"));
    count_identity(&mut m, &json!(2), Some("B"));
    assert_eq!(m["1"], ("B".to_owned(), 2));
    assert_eq!(m["2"].1, 1);
}
async fn retention_days(c: &Config) -> u64 {
    if let Ok(v) = tokio::fs::read_to_string(c.plex_file.with_file_name("plex-retention.txt")).await
    {
        if let Ok(n) = v.trim().parse::<u64>() {
            if (1..=365).contains(&n) {
                return n;
            }
        }
    }
    std::env::var("PLEX_STATS_RETENTION_DAYS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|v| (1..=365).contains(v))
        .unwrap_or(90)
}
fn expire_window(stats: &mut Observations, now: u64, days: u64) {
    if stats.window_start == 0 {
        stats.window_start = if stats.last_sample == 0 {
            now
        } else {
            stats.last_sample
        };
    }
    if now.saturating_sub(stats.window_start) >= days * 86400 {
        *stats = Observations::default();
        stats.window_start = now;
    }
}
#[test]
fn retention_window_expires_at_boundary() {
    let mut s = Observations {
        samples: 4,
        ..Default::default()
    };
    expire_window(&mut s, 100, 1);
    expire_window(&mut s, 86499, 1);
    assert_eq!(s.samples, 4);
    expire_window(&mut s, 86500, 1);
    assert_eq!(s.samples, 0);
    assert_eq!(s.window_start, 86500);
}
pub(super) fn record_sample(stats: &mut Observations, data: &Value, now: u64) {
    stats.samples = stats.samples.saturating_add(1);
    stats.last_sample = now;
    for item in data["sessions"].as_array().into_iter().flatten() {
        if item["state"].as_str() != Some("playing") {
            continue;
        }
        stats.playing_samples = stats.playing_samples.saturating_add(1);
        count_label(&mut stats.users, item["user"].as_str());
        let label = match (item["series"].as_str(), item["title"].as_str()) {
            (Some(series), Some(title)) => Some(format!("{} · {}", series, title)),
            (_, Some(title)) => Some(title.to_owned()),
            _ => None,
        };
        count_label(&mut stats.media, label.as_deref());
        let mode = match item["mode"].as_str() {
            Some("direct_play") => "direct_play",
            Some("direct_stream") => "direct_stream",
            Some("transcode") => "transcode",
            _ => "unknown",
        };
        let count = stats.modes.entry(mode.into()).or_default();
        *count = count.saturating_add(1);
    }
}
// Session identifiers remain in memory and are never exposed through the API.
fn playing_keys(raw: &Value) -> std::collections::BTreeSet<(String, String, String)> {
    raw.pointer("/MediaContainer/Metadata")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|v| v.pointer("/Player/state").and_then(Value::as_str) == Some("playing"))
        .filter_map(|v| {
            let id = |v: &Value| {
                v.as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 256)
                    .map(str::to_owned)
                    .or_else(|| v.as_u64().map(|n| n.to_string()))
            };
            Some((
                id(v.pointer("/Session/id").unwrap_or(&Value::Null))
                    .or_else(|| id(&v["sessionKey"]))?,
                id(&v["ratingKey"])?,
                id(v.pointer("/User/id")?)?,
            ))
        })
        .collect()
}
fn observed_seconds(
    previous: &std::collections::BTreeSet<(String, String, String)>,
    current: &std::collections::BTreeSet<(String, String, String)>,
    elapsed: u64,
) -> u64 {
    if elapsed > 45 {
        return 0;
    }
    (previous.intersection(current).count() as u64).saturating_mul(elapsed.min(30))
}
#[cfg(test)]
#[test]
fn observation_duration_excludes_gaps_and_new_sessions() {
    let a = std::collections::BTreeSet::from([("session".into(), "media".into(), "user".into())]);
    assert_eq!(observed_seconds(&a, &a, 30), 30);
    assert_eq!(observed_seconds(&a, &a, 60), 0);
    assert_eq!(observed_seconds(&a, &Default::default(), 30), 0);
}
type PreviousPlexObservation = (
    String,
    std::time::Instant,
    std::collections::BTreeSet<(String, String, String)>,
);

pub(crate) async fn collect(c: Shared) {
    let mut previous: Option<PreviousPlexObservation> = None;
    let mut interval = tokio::time::interval(std::time::Duration::from_secs(30));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        let prior = previous.take();
        let Some(s) = c.plex.read().await.clone() else {
            continue;
        };
        let Ok(server) = probe(&s, c.network_policy).await else {
            continue;
        };
        let Some(id) = server["machineIdentifier"].as_str() else {
            continue;
        };
        use sha2::Digest;
        let key = crate::security::crypto::lower_hex(&sha2::Sha256::digest(id.as_bytes()));
        let path = c
            .plex_file
            .with_file_name(format!("plex-observations-{}.json", key));
        let Ok(raw) = read(&s, "/status/sessions", c.network_policy).await else {
            continue;
        };
        let Ok(data) = sessions(&raw) else {
            continue;
        };
        let Ok(mut stats) = load_observations(&path).await else {
            continue;
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        expire_window(&mut stats, now, retention_days(&c).await);
        let keys = playing_keys(&raw);
        let instant = std::time::Instant::now();
        if let Some((old_key, old_time, old_keys)) = prior {
            if old_key == key {
                stats.observed_play_seconds = stats.observed_play_seconds.saturating_add(
                    observed_seconds(&old_keys, &keys, instant.duration_since(old_time).as_secs()),
                );
            }
        }
        record_sample(&mut stats, &data, now);
        record_identities(&mut stats, &raw);
        previous = Some((key, instant, keys));
        let Ok(bytes) = serde_json::to_vec(&stats) else {
            continue;
        };
        if crate::storage::json_file::JsonFile::<()>::new(path)
            .save_bytes(&bytes)
            .await
            .is_err()
        {
            tracing::warn!("Plex observations could not be persisted");
        }
    }
}
pub(crate) async fn statistics(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let Some(s) = c.plex.read().await.clone() else {
        return Ok(Json(json!({"configured":false})));
    };
    let server = probe(&s, c.network_policy).await?;
    let id = server["machineIdentifier"]
        .as_str()
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Serveur Plex non identifié"))?;
    use sha2::Digest;
    let key = crate::security::crypto::lower_hex(&sha2::Sha256::digest(id.as_bytes()));
    let mut stats = load_observations(
        &c.plex_file
            .with_file_name(format!("plex-observations-{}.json", key)),
    )
    .await
    .map_err(|_| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Statistiques Plex indisponibles",
        )
    })?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    expire_window(&mut stats, now, retention_days(&c).await);
    Ok(Json(
        json!({"configured":true,"observations":stats,"intervalSeconds":30,"retentionDays":retention_days(&c).await,"retentionMode":"fixed_window","source":"vision_samples"}),
    ))
}

pub(crate) async fn save_retention(
    State(c): State<Shared>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let days = body["days"]
        .as_u64()
        .filter(|n| (1..=365).contains(n))
        .ok_or_else(|| error(StatusCode::BAD_REQUEST, "Durée invalide"))?;
    let path = c.plex_file.with_file_name("plex-retention.txt");
    let result = crate::storage::json_file::JsonFile::<()>::new(path)
        .save_bytes(days.to_string().as_bytes())
        .await;
    result.map_err(|_| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Enregistrement impossible",
        )
    })?;
    Ok(Json(json!({"days":days})))
}
