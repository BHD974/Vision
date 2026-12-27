//! Safe, bounded Portainer observations; no control operations.
use super::*;
use std::collections::{BTreeMap, HashSet};

#[path = "portainer_topology.rs"]
mod topology;

const LIMIT: usize = 50;

/// Docker's explicit zero start time, not a valid runtime timestamp.
pub(crate) const NEVER_STARTED_STAMP: &str = "0001-01-01T00:00:00Z";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Args {
    environment: Option<u64>,
    container_id: Option<String>,
    #[serde(default)]
    offset: usize,
    #[serde(default)]
    topology: bool,
}

/// Only a page offset is accepted from the administrator's map.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MapPage {
    #[serde(default)]
    offset: usize,
}

/// Reads the same sanitized inventory as the scoped assistant view.
pub(crate) async fn map(
    State(c): State<Shared>,
    Path(environment): Path<u64>,
    axum::extract::Query(page): axum::extract::Query<MapPage>,
) -> Result<Json<Value>, ApiError> {
    let input = json!({"environment":environment,"topology":true,"offset":page.offset});
    let args = parse(input).ok_or_else(|| error(StatusCode::BAD_REQUEST, "Page invalide"))?;
    Ok(Json(read(&c, args).await))
}

pub(crate) fn schema() -> Value {
    json!({"type":"object","additionalProperties":false,
        "properties":{"environment":{"type":"integer","minimum":1},
            "containerId":{"type":"string","pattern":"^[a-fA-F0-9]{64}$","description":"Exact full Docker container ID; requires environment and offset=0"},
            "topology":{"type":"boolean","description":"Read-only links in one environment. No containerId. References are snapshot-local. Shared resources never prove dependency."},
            "offset":{"type":"integer","minimum":0,"maximum":100000}}})
}

pub(crate) fn parse(value: Value) -> Option<Args> {
    let args: Args = serde_json::from_value(value).ok()?;
    (args.environment != Some(0)
        && args.offset <= 100_000
        && (!args.topology || (args.environment.is_some() && args.container_id.is_none()))
        && args.container_id.as_deref().is_none_or(|id| {
            valid_container_id(id) && args.environment.is_some() && args.offset == 0
        }))
    .then_some(args)
}

fn state(raw: &str) -> &'static str {
    match raw {
        "created" => "created",
        "running" => "running",
        "paused" => "paused",
        "restarting" => "restarting",
        "removing" => "removing",
        "exited" => "exited",
        "dead" => "dead",
        _ => "unknown",
    }
}

fn list_health(status: &str) -> &'static str {
    if status.ends_with("(unhealthy)") {
        "unhealthy"
    } else if status.ends_with("(healthy)") {
        "healthy"
    } else if status.ends_with("(health: starting)") {
        "starting"
    } else {
        "unknown"
    }
}

fn inspect_health(raw: &Value) -> &'static str {
    match raw.as_str() {
        Some("healthy") => "healthy",
        Some("unhealthy") => "unhealthy",
        Some("starting") => "starting",
        _ => "unknown",
    }
}

fn assessment(state: &str, health: &str) -> &'static str {
    match (state, health) {
        ("running", "healthy") => "runningHealthy",
        ("running", "unhealthy") => "runningUnhealthy",
        ("running", "starting") => "healthStarting",
        ("running", _) => "runningHealthUnknown",
        ("exited" | "dead", _) => "stopped",
        ("paused", _) => "paused",
        ("restarting", _) => "restarting",
        ("created" | "removing", _) => "transitional",
        _ => "unknown",
    }
}

fn safe_name(value: &str) -> Option<&str> {
    let name = value.strip_prefix('/').unwrap_or(value);
    (!name.is_empty()
        && name.len() <= 180
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b)))
    .then_some(value)
}

fn image_label(value: &str) -> Option<&str> {
    // The final image component is useful without disclosing a registry hostname.
    let leaf = value.rsplit('/').next()?;
    (!leaf.is_empty()
        && leaf.len() <= 180
        && leaf
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-:@".contains(&b)))
    .then_some(leaf)
}

fn container_view(item: &Container) -> Value {
    let runtime = state(&item.state);
    let health = list_health(&item.status);
    let names: Vec<_> = item
        .names
        .iter()
        .filter_map(|name| safe_name(name))
        .take(20)
        .collect();
    json!({"id":item.id,"names":names,"image":image_label(&item.image),"imageIsLabel":true,
        "state":runtime,"status":assessment(runtime,health),"health":health,
        "healthEvidence":"listStatus","stopIntent":"unknown"})
}

fn container_page(environment: u64, mut items: Vec<Container>, offset: usize) -> Value {
    items.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    let mut ids = HashSet::new();
    let mut skipped = 0;
    let mut states = BTreeMap::new();
    let mut projected = Vec::new();
    for item in &items {
        if !valid_container_id(&item.id) || !ids.insert(&item.id) {
            skipped += 1;
            continue;
        }
        let view = container_view(item);
        *states
            .entry(assessment(state(&item.state), list_health(&item.status)))
            .or_insert(0) += 1;
        projected.push(view);
    }
    let total = projected.len();
    let page: Vec<_> = projected.into_iter().skip(offset).take(LIMIT).collect();
    let next = offset.saturating_add(page.len());
    json!({"environment":environment,"availability":if skipped == 0 {"confirmed"} else {"partial"},
        "items":page,"total":total,"offset":offset,"nextOffset":(next < total).then_some(next),
        "skipped":skipped,"diagnosticCounts":states,"countsScope":"validInventoryBeforePagination",
        "readOnly":true,"executionAllowed":false})
}

fn environment_page(mut items: Vec<Environment>, offset: usize) -> Value {
    items.sort_unstable_by_key(|item| item.id);
    let mut ids = HashSet::new();
    let mut skipped = 0;
    let mut projected = Vec::new();
    for item in &items {
        if item.id == 0 || !ids.insert(item.id) {
            skipped += 1;
            continue;
        }
        let name = item.name.as_str();
        let name =
            (!name.trim().is_empty() && name.len() <= 180 && !name.chars().any(char::is_control))
                .then_some(name);
        projected.push(json!({"id":item.id,"name":name,"kind":item.kind}));
    }
    let total = projected.len();
    let page: Vec<_> = projected.into_iter().skip(offset).take(LIMIT).collect();
    let next = offset.saturating_add(page.len());
    json!({"availability":if skipped == 0 {"confirmed"} else {"partial"},
        "items":page,"total":total,"offset":offset,"nextOffset":(next < total).then_some(next),
        "skipped":skipped,"readOnly":true,"executionAllowed":false})
}

/// Canonical Docker UTC start time, preserving nanoseconds for ordering.
pub(crate) fn start_stamp(raw: &str) -> Option<String> {
    let time = raw.strip_suffix('Z')?;
    let (main, fraction) = time.split_once('.').unwrap_or((time, "0"));
    if main.len() != 19
        || !main.is_ascii()
        || fraction.is_empty()
        || fraction.len() > 9
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let bytes = main.as_bytes();
    if bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
        || !bytes
            .iter()
            .enumerate()
            .all(|(i, b)| [4, 7, 10, 13, 16].contains(&i) || b.is_ascii_digit())
    {
        return None;
    }
    let year = main[..4].parse::<u32>().ok()?;
    let month = main[5..7].parse::<u32>().ok()?;
    let day = main[8..10].parse::<u32>().ok()?;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max_day = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return None,
    };
    if year < 1970
        || !(1..=max_day).contains(&day)
        || main[11..13].parse::<u8>().ok()? >= 24
        || main[14..16].parse::<u8>().ok()? >= 60
        || main[17..19].parse::<u8>().ok()? >= 60
    {
        return None;
    }
    Some(format!("{main}.{fraction:0<9}Z"))
}

fn detail(environment: u64, item: &Container, raw: &Value) -> Option<Value> {
    if raw["Id"].as_str() != Some(item.id.as_str()) || !raw["State"].is_object() {
        return None;
    }
    let observed = &raw["State"];
    let runtime = state(observed["Status"].as_str().unwrap_or_default());
    let health = inspect_health(&observed["Health"]["Status"]);
    let running = observed["Running"].as_bool();
    let conflict = running.is_some_and(|flag| {
        (runtime == "running" && !flag)
            || (matches!(runtime, "created" | "exited" | "dead") && flag)
    });
    let start_error = observed["Error"].as_str().map(|s| !s.is_empty());
    let never_started = observed["StartedAt"] == NEVER_STARTED_STAMP
        && matches!(runtime, "created" | "exited")
        && running == Some(false);
    let mut container = container_view(item);
    container["listState"] = container["state"].clone();
    container["state"] = json!(runtime);
    container["health"] = json!(health);
    container["healthEvidence"] = json!("dockerInspect");
    container["status"] = json!(if conflict {
        "conflictingRuntimeEvidence"
    } else {
        assessment(runtime, health)
    });
    Some(
        json!({"environment":environment,"availability":"confirmed","container":container,
        "runtimeErrorReported":start_error,"running":running,"stateConflict":conflict,"restartCount":raw["RestartCount"].as_u64(),
        "startedAt":observed["StartedAt"].as_str().and_then(start_stamp),"neverStarted":never_started,
        "exitCode":observed["ExitCode"].as_i64(),"oomKilled":observed["OOMKilled"].as_bool(),
        "paused":observed["Paused"].as_bool(),"restarting":observed["Restarting"].as_bool(),
        "readOnly":true,"executionAllowed":false,"restartOutcomeVerified":false}),
    )
}

async fn fetch(c: &Shared, args: Args) -> Option<Value> {
    let settings = SETTINGS.load::<Settings>(c).await.ok()??;
    let client = Client::connect(c, &settings).await.ok()?;
    let mut result = observe(&client, args, None).await?;
    if result["source"] == "portainerContainerList" {
        alerts::attach(c, &mut result).await;
    } else if let (Some(environment), Some(id)) = (
        result["environment"].as_u64(),
        result["container"]["id"].as_str(),
    ) {
        let snapshot = alerts::summary(c, environment, id).await;
        result["monitoring"] = snapshot;
    }
    let current = SETTINGS.load::<Settings>(c).await.ok()??;
    (current.url == settings.url && current.api_key == settings.api_key).then_some(result)
}

pub(super) async fn observe(
    client: &Client,
    args: Args,
    policy: Option<&super::restart_policy::Policy>,
) -> Option<Value> {
    let Some(environment) = args.environment else {
        return Some(environment_page(
            client.environments().await.ok()?,
            args.offset,
        ));
    };
    if args.topology {
        let rows = client.listed(environment).await.ok()?;
        return Some(topology::page(environment, rows, args.offset));
    }
    let items = client.containers(environment).await.ok()?;
    let Some(id) = args.container_id else {
        return Some(container_page(environment, items, args.offset));
    };
    let mut matching = items.iter().filter(|item| item.id == id);
    let item = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    let raw: Value = client
        .read(&format!(
            "/api/endpoints/{environment}/docker/containers/{id}/json"
        ))
        .await
        .ok()?;
    let mut result = detail(environment, item, &raw)?;
    let target = super::restart_policy::Target {
        environment,
        container_id: id,
        confirm_network_risk: None,
    };
    let risk = super::restart_policy::preflight(policy, &target, item, &raw);
    result["riskLevel"] = risk["riskLevel"].clone();
    result["stopIntent"] = json!("unknown");
    if policy.is_some() {
        result["restartPreflight"] = json!({"reviewEligible":risk["reviewEligible"]});
    }
    Some(result)
}

pub(crate) async fn read(c: &Shared, args: Args) -> Value {
    let result = tokio::time::timeout(std::time::Duration::from_secs(12), fetch(c, args)).await;
    result.ok().flatten().unwrap_or_else(
        || json!({"availability":"unavailable","items":[],"readOnly":true,"executionAllowed":false}),
    )
}

#[cfg(test)]
#[path = "portainer_diagnostics_tests.rs"]
mod tests;
