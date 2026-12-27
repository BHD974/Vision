//! Read-only relationships from one bounded Docker list response.
use super::*;
use std::collections::BTreeSet;

const MAX_LINKS: usize = 32;
const MAX_DEPENDENCIES: usize = 32;
const MAX_LABEL_BYTES: usize = 4096;

#[derive(Deserialize)]
struct Row {
    #[serde(flatten)]
    container: Container,
    #[serde(rename = "NetworkSettings", default)]
    networks: Value,
    #[serde(rename = "Mounts", default)]
    mounts: Value,
    #[serde(rename = "Labels", default)]
    labels: Value,
}

#[derive(Default)]
struct Resources {
    networks: BTreeMap<String, usize>,
    volumes: BTreeMap<String, usize>,
    services: BTreeMap<String, usize>,
}

fn number(map: &mut BTreeMap<String, usize>, key: String) -> usize {
    let next = map.len() + 1;
    *map.entry(key).or_insert(next)
}

fn name(raw: &str) -> Option<&str> {
    safe_name(raw).filter(|s| !s.starts_with('/'))
}

fn service(row: &Row) -> Option<String> {
    let project = name(row.labels["com.docker.compose.project"].as_str()?)?;
    let service = name(row.labels["com.docker.compose.service"].as_str()?)?;
    Some(format!("{project}/{service}"))
}

#[derive(Clone, Copy)]
enum Declaration {
    Compose,
    Manual,
    Hint,
}

impl Declaration {
    fn label(self) -> &'static str {
        match self {
            Self::Compose => "com.docker.compose.depends_on",
            Self::Manual => "vision.depends_on",
            Self::Hint => "vision.possible_depends_on",
        }
    }

    fn provenance(self) -> (&'static str, &'static str) {
        match self {
            Self::Compose => ("declared", "composeDependsOnLabel"),
            Self::Manual => ("declared", "manualLabel"),
            Self::Hint => ("hypothesis", "possibleDependencyLabel"),
        }
    }
}

fn dependencies(
    row: &Row,
    services: &BTreeMap<String, usize>,
    kind: Declaration,
) -> (BTreeSet<usize>, usize) {
    let mut resolved = BTreeSet::new();
    let raw = &row.labels[kind.label()];
    if raw.is_null() || raw == "" {
        return (resolved, 0);
    }
    let Some(service) = service(row) else {
        return (resolved, 1);
    };
    let Some((project, _)) = service.split_once('/') else {
        return (resolved, 1);
    };
    let Some(value) = raw.as_str().filter(|s| s.len() <= MAX_LABEL_BYTES) else {
        return (resolved, 1);
    };
    let mut unknown = 0;
    for (i, item) in value.split(',').enumerate() {
        let target = match kind {
            Declaration::Compose => item.split(':').next().and_then(name),
            Declaration::Manual | Declaration::Hint => name(item.trim()),
        };
        let id = target.and_then(|key| services.get(&format!("{project}/{key}")));
        if i >= MAX_DEPENDENCIES {
            unknown += 1;
        } else if let Some(id) = id {
            resolved.insert(*id);
        } else {
            unknown += 1;
        }
    }
    (resolved, unknown)
}

fn resources(row: &Row, refs: &mut Resources, env: u64) -> Value {
    let networks = row.networks["Networks"].as_object();
    let mounts = row.mounts.as_array();
    let mut hidden = 0usize;
    let mut missing = 0usize;
    let mut network_ids = BTreeSet::new();
    let mut volume_ids = BTreeSet::new();
    for network in networks.into_iter().flat_map(|map| map.values()) {
        let raw = network["NetworkID"].as_str();
        let id = raw.filter(|v| valid_container_id(v));
        if let Some(id) = id {
            network_ids.insert(number(&mut refs.networks, id.to_ascii_lowercase()));
        } else {
            missing += 1;
        }
    }
    for mount in mounts.into_iter().flatten() {
        let label = mount["Name"].as_str().and_then(name);
        let kind = mount["Type"].as_str();
        if let (Some("volume"), Some(label)) = (kind, label) {
            volume_ids.insert(number(&mut refs.volumes, label.to_owned()));
        } else {
            hidden += 1;
        }
    }
    let mut links = Vec::new();
    for id in network_ids {
        links.push(
            json!({"kind":"network","target":format!("{env}/network/{id}"),
            "evidence":"confirmed","source":"dockerNetworkSettings"}),
        );
    }
    for id in volume_ids {
        links.push(
            json!({"kind":"volume","target":format!("{env}/volume/{id}"),
            "evidence":"confirmed","source":"dockerVolumeMount"}),
        );
    }
    let owner = service(row).and_then(|key| refs.services.get(&key));
    if let Some(id) = owner {
        links.push(
            json!({"kind":"service","target":format!("{env}/service/{id}"),
                "evidence":"declared","source":"composeServiceLabel"}),
        );
    }
    let mut unresolved = 0;
    for kind in [Declaration::Compose, Declaration::Manual, Declaration::Hint] {
        let (targets, unknown) = dependencies(row, &refs.services, kind);
        unresolved += unknown;
        let (evidence, source) = kind.provenance();
        for id in targets {
            links.push(
                json!({"kind":"dependsOn","target":format!("{env}/service/{id}"),
                "evidence":evidence,"source":source}),
            );
        }
    }
    let truncated = links.len() > MAX_LINKS;
    links.truncate(MAX_LINKS);
    let mut result = container_view(&row.container);
    result["networksKnown"] = json!(networks.is_some() && missing == 0);
    result["mountsKnown"] = json!(mounts.is_some());
    result["hiddenMounts"] = json!(hidden);
    result["unresolvedDependencies"] = json!(unresolved);
    result["linksTruncated"] = json!(truncated);
    result["links"] = Value::Array(links);
    result
}

fn signal(row: &Row) -> Option<&'static str> {
    let item = &row.container;
    match assessment(state(&item.state), list_health(&item.status)) {
        s @ ("stopped" | "runningUnhealthy" | "restarting" | "paused") => Some(s),
        _ => None,
    }
}

#[derive(Default)]
struct Evidence {
    replicas: usize,
    signals: usize,
    common: BTreeSet<usize>,
    consumers: Vec<usize>,
    nearest: Option<(usize, usize)>,
}

fn impacts(rows: &[Row], refs: &Resources) -> Vec<Evidence> {
    let mut graph: Vec<_> = (0..=refs.services.len())
        .map(|_| Evidence::default())
        .collect();
    for row in rows {
        let Some(id) = service(row).and_then(|key| refs.services.get(&key)) else {
            continue;
        };
        let node = &mut graph[*id];
        let (targets, _) = dependencies(row, &refs.services, Declaration::Compose);
        if node.replicas == 0 {
            node.common = targets;
        } else {
            node.common.retain(|id| targets.contains(id));
        }
        node.replicas += 1;
        node.signals += usize::from(signal(row).is_some());
    }
    let mut queue = std::collections::VecDeque::new();
    for id in 1..graph.len() {
        let node = &mut graph[id];
        if node.signals == node.replicas {
            node.nearest = Some((id, 0));
            queue.push_back((id, id, 0));
        }
        for target in std::mem::take(&mut node.common) {
            graph[target].consumers.push(id);
        }
    }
    // Visit each service once, even when declarations form cycles.
    while let Some((id, source, hops)) = queue.pop_front() {
        for next in std::mem::take(&mut graph[id].consumers) {
            if graph[next].nearest.is_none() {
                graph[next].nearest = Some((source, hops + 1));
                queue.push_back((next, source, hops + 1));
            }
        }
    }
    graph
}

fn annotate(item: &mut Value, row: &Row, node: Option<&Evidence>, env: u64) {
    item["incidentSignal"] = json!(signal(row));
    let Some(node) = node else {
        return;
    };
    item["replicaEvidenceMixed"] = json!(node.signals > 0 && node.signals < node.replicas);
    if let Some((source, hops)) = node.nearest.filter(|(_, hops)| *hops > 0) {
        item["possibleImpact"] = json!({"source":format!("{env}/service/{source}"),
            "hops":hops,"causeVerified":false,"evidence":Declaration::Compose.provenance().1});
    }
}

/// Projects a page with environment-local references valid only for this inventory.
pub(super) fn page(environment: u64, raw: Vec<Value>, offset: usize) -> Value {
    let count = raw.len();
    let mut records = BTreeMap::new();
    for value in raw {
        let Some(id) = value["Id"].as_str().filter(|id| valid_container_id(id)) else {
            continue;
        };
        let key = id.to_ascii_lowercase();
        let row = serde_json::from_value::<Row>(value).ok();
        if records.insert(key.clone(), row).is_some() {
            records.insert(key, None);
        }
    }
    let rows: Vec<_> = records.into_values().flatten().collect();
    let mut refs = Resources::default();
    for row in &rows {
        if let Some(key) = service(row) {
            number(&mut refs.services, key);
        }
    }
    let graph = impacts(&rows, &refs);
    let signals = rows.iter().filter(|row| signal(row).is_some()).count();
    let total = rows.len();
    let skipped = count - total;
    let mut items = Vec::new();
    let end = offset.saturating_add(LIMIT);
    for (i, row) in rows.iter().take(end).enumerate() {
        let mut item = resources(row, &mut refs, environment);
        if i >= offset {
            let id = service(row).and_then(|key| refs.services.get(&key));
            annotate(&mut item, row, id.map(|id| &graph[*id]), environment);
            items.push(item);
        }
    }
    json!({"environment":environment,"observedAt":crate::security::session::now(),
        "availability":"partial","source":"portainerContainerList","referenceScope":"currentInventory",
        "incidentSignals":signals,"items":items,"total":total,"offset":offset,"nextOffset":(end < total).then_some(end),
        "skipped":skipped,"readOnly":true,"executionAllowed":false,"hostIdentityVerified":false,
        "sharedResourceProvesDependency":false,"completeTopologyEstablished":false})
}
