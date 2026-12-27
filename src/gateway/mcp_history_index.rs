//! Bounded persistent personal event cache, isolated by configured identity.
use super::*;
use crate::gateway::personal_identity::PersonalIdentity;
use crate::storage::json_file::JsonFile;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
#[path = "mcp_history_groups.rs"]
mod groups;
#[path = "mcp_history_index_plex.rs"]
mod plex;
pub(super) use plex::resume_due;
#[path = "mcp_history_progress.rs"]
mod progress;
#[path = "mcp_history_index_quven.rs"]
mod quven;
#[path = "mcp_history_statistics.rs"]
mod statistics;

#[cfg(target_os = "linux")]
#[path = "mcp_history_index_recovery.rs"]
pub(super) mod recovery;
const RESULT_PAGE: usize = 50;
const MAX_EVENTS: usize = 20_000;
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Index {
    identity: PersonalIdentity,
    connection: String,
    events: Vec<Value>,
    updated_at: u64,
    truncated: bool,
    next_page: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    backfill_finished_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_page_limit_reached: Option<bool>,
}
fn resume_page(page: u64) -> u64 {
    if page > MAX_PAGE {
        return 0;
    }
    page
}
fn file(c: &Shared, source: Source) -> JsonFile<Index> {
    let name = match source {
        Source::Plex => "personal-plex-index.json",
        Source::Quven => "personal-quven-index.json",
        Source::Jellyfin => "personal-jellyfin-index.json",
    };
    JsonFile::new(c.gateway.file.with_file_name(name))
}

pub(super) async fn connection(c: &Shared, source: Source) -> Option<String> {
    let settings = match source {
        Source::Plex => c.plex.read().await.clone(),
        Source::Quven => {
            return crate::quven::mcp::personal_connection(c).await;
        }
        Source::Jellyfin => c.jellyfin.read().await.clone(),
    }?;
    fingerprint(&settings)
}

pub(crate) fn fingerprint(settings: &crate::models::RadarrSettings) -> Option<String> {
    let bytes = serde_json::to_vec(&(&settings.url, &settings.api_key)).ok()?;
    Some(crate::security::crypto::lower_hex(&Sha256::digest(bytes)))
}
fn sort_events(events: &mut [Value]) {
    events.sort_by_cached_key(|item| std::cmp::Reverse(history_utc::event_time(item)));
}
fn merge(index: &mut Index, items: &[Value]) {
    // Keep only incoming identities in memory, even when the index is full.
    let mut new: HashSet<_> = items.iter().collect();
    for existing in &index.events {
        if new.is_empty() {
            return;
        }
        new.remove(existing);
    }
    if new.is_empty() {
        return;
    }
    for item in items {
        if new.remove(item) {
            index.events.push(item.clone());
        }
    }
    sort_events(&mut index.events);
    if index.events.len() > MAX_EVENTS {
        index.truncated = true;
        index.events.truncate(MAX_EVENTS);
    }
}

pub(super) async fn store(
    c: &Shared,
    profile: &IdentitySnapshot,
    source: Source,
    expected_connection: &str,
    items: &[Value],
    start: u64,
    next: Option<u64>,
) -> bool {
    let _guard = c.gateway.history_lock.lock().await;
    if !profile.current(c) || connection(c, source).await.as_deref() != Some(expected_connection) {
        return false;
    }
    let identity = &profile.identity;
    let file = file(c, source);
    let Ok(mut index) = file.load_or_default().await else {
        return false;
    };
    if &index.identity != identity || index.connection != expected_connection {
        index = Index {
            identity: identity.clone(),
            connection: expected_connection.to_owned(),
            ..Index::default()
        };
    }
    match source {
        Source::Quven => quven::merge_resume(&mut index, items),
        Source::Plex => plex::merge_events(&mut index, items),
        Source::Jellyfin => merge(&mut index, items),
    }
    if start == resume_page(index.next_page) {
        index.next_page = next.unwrap_or(0).min(MAX_PAGE);
        index.source_page_limit_reached = next.filter(|&page| page > MAX_PAGE).map(|_| true);
        if matches!(source, Source::Plex) && next.is_none() {
            index.backfill_finished_at = Some(crate::security::session::now());
        }
    }
    index.updated_at = crate::security::session::now();
    if connection(c, source).await.as_deref() != Some(expected_connection) {
        return false;
    }
    file.save(&index).await.is_ok()
}
pub(super) async fn cursor(c: &Shared, identity: &PersonalIdentity, source: Source) -> u64 {
    let Some(connection) = connection(c, source).await else {
        return 0;
    };
    match file(c, source).load_or_default().await {
        Ok(index) if &index.identity == identity && index.connection == connection => {
            resume_page(index.next_page)
        }
        _ => 0,
    }
}

// Reuse the metadata cache; never rewrite or duplicate the original event rows.
pub(super) async fn refresh_plex_metadata(c: &Shared) {
    let Some(profile) = IdentitySnapshot::capture(c).await else {
        return;
    };
    let Ok(mut stored) = matching_index(c, &profile.identity, Source::Plex).await else {
        return;
    };
    if !profile.current(c) {
        return;
    }
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(12);
    crate::plex::personal_metadata(
        c,
        &mut stored.events,
        deadline,
        false,
        &stored.connection,
        profile.revision,
    )
    .await;
}
fn coverage(source: Source, index: &Index) -> Value {
    let evidence = if matches!(source, Source::Quven) {
        personal_quven::evidence()
    } else {
        identity_evidence(!index.events.is_empty())
    };
    let oldest = index
        .events
        .iter()
        .filter_map(history_utc::event_time)
        .min();
    let newest = index
        .events
        .iter()
        .filter_map(history_utc::event_time)
        .max();
    let unknown_dates = index
        .events
        .iter()
        .filter(|item| history_utc::event_time(item).is_none())
        .count();
    json!({"source":source_name(source),"status":"indexed","events":index.events.len(),"identityEvidence":evidence,
        "oldestIndexedEventUtc":oldest,"newestIndexedEventUtc":newest,
        "eventsWithUnknownDate":unknown_dates,"retentionLimit":MAX_EVENTS,
        "updatedAt":index.updated_at,"indexTruncated":index.truncated,
        "resumeSourcePage":resume_page(index.next_page),"completeHistoryEstablished":false,"sourcePageLimitReached":index.source_page_limit_reached == Some(true),
        "backfillDeferredUntilUnix":plex::deferred_until(index, crate::security::session::now())})
}

pub(super) async fn read(
    c: &Shared,
    identity: &PersonalIdentity,
    args: &Args,
    revision: u64,
) -> Value {
    let mut index = Index::default();
    let mut sources = Vec::new();
    let mut bindings = Vec::new();
    let selected = if args.combined {
        vec![Source::Plex, Source::Quven, Source::Jellyfin]
    } else {
        vec![args.source]
    };
    for source in selected {
        match matching_index(c, identity, source).await {
            Ok(other) => {
                sources.push(coverage(source, &other));
                bindings.push((source, other.connection.clone()));
                if args.combined {
                    index
                        .events
                        .extend(other.events.into_iter().map(|mut event| {
                            if event.is_object() {
                                event["source"] = json!(source_name(source));
                            }
                            event
                        }));
                    index.updated_at = index.updated_at.max(other.updated_at);
                    index.truncated |= other.truncated;
                } else {
                    index = other;
                }
            }
            Err(reason) => sources.push(unavailable_coverage(source, reason)),
        }
    }
    if bindings.is_empty() {
        let mut result = provider::unavailable("noMatchingPersonalIndex");
        result["sourceCoverage"] = json!(sources);
        return result;
    }
    if args.combined {
        sort_events(&mut index.events);
    }
    let matched_identity = !index.events.is_empty();
    let considered = index.events.len();
    let mut items = index.events;
    projection::remove_private_event_refs(&mut items);
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(12);
    let plex_binding = bindings
        .iter()
        .find(|(source, _)| matches!(source, Source::Plex))
        .map(|(_, connection)| (connection.as_str(), revision));
    if args.use_catalogue() {
        catalogue::enrich(c, &mut items, deadline, args, plex_binding).await;
    } else {
        if let Some((connection, revision)) = plex_binding {
            crate::plex::personal_metadata(
                c,
                &mut items,
                tokio::time::Instant::now(),
                args.combined,
                connection,
                revision,
            )
            .await;
        }
        catalogue::fill_missing_genres(&mut items);
    }
    let all_groups = if args.recommend {
        groups::summarize(&items)
    } else {
        Vec::new()
    };
    let coverage = catalogue::filter_events(&mut items, args);
    let mut matched_statistics = statistics::summarize(&items, args);
    if args.group {
        items = groups::filtered(items, args, &mut matched_statistics);
    }
    if args.recommend {
        let mut result = crate::seerr::recommend(c, &items, &all_groups, args.memory).await;
        if !bindings_current(c, &bindings).await {
            return provider::unavailable("connectionChanged");
        }
        result["filterCoverage"] = coverage;
        result["matchedStatistics"] = matched_statistics;
        annotate(&mut result, args, matched_identity, considered, sources);
        return result;
    }
    if let Some(id) = args.series_id {
        let mut result = progress::compare(c, &items, id, args.page).await;
        if !bindings_current(c, &bindings).await {
            return provider::unavailable("connectionChanged");
        }
        result["filterCoverage"] = coverage;
        result["matchedStatistics"] = matched_statistics;
        annotate(&mut result, args, matched_identity, considered, sources);
        return result;
    }
    if !bindings_current(c, &bindings).await {
        return provider::unavailable("connectionChanged");
    }
    let total = items.len();
    let offset = args.page as usize * RESULT_PAGE;
    let limit = args.pages as usize * RESULT_PAGE;
    let items: Vec<_> = items.into_iter().skip(offset).take(limit).collect();
    let mut result = json!({
        "availability":"partial","items":items,"serverWide":false,
        "personalHistoryEstablished":matched_identity,
        "completeHistoryEstablished":false,"absenceProvesUnwatched":false,
        "filterCoverage":coverage,"filterScope":"indexedPersonalEvents","matchedResults":total,
        "matchedStatistics":matched_statistics,
        "grouped":args.group,"combinedSources":args.combined,
        "playEventsMayOverlapAcrossSources":true,
        "page":args.page,"pageSize":RESULT_PAGE,"pagesRequested":args.pages,
        "nextPage":(offset + limit < total).then_some(args.page + args.pages),
        "updatedAt":index.updated_at,"indexTruncated":index.truncated,
        "resumeSourcePage":(!args.combined).then_some(resume_page(index.next_page)),
        "resultsMayRepeatAcrossSources":true
    });
    annotate(&mut result, args, matched_identity, considered, sources);
    result
}

async fn matching_index(
    c: &Shared,
    identity: &PersonalIdentity,
    source: Source,
) -> Result<Index, &'static str> {
    if !matches!(source, Source::Quven) && !configured(identity, source) {
        return Err("personalIdentityNotConfigured");
    }
    let connection = connection(c, source).await.ok_or("connectionUnavailable")?;
    let stored = file(c, source)
        .load_or_default()
        .await
        .map_err(|_| "indexUnreadable")?;
    if &stored.identity != identity || stored.connection != connection {
        return Err("noMatchingPersonalIndex");
    }
    Ok(stored)
}

fn unavailable_coverage(source: Source, reason: &str) -> Value {
    json!({"source":source_name(source),"status":"unavailable","reason":reason,
        "events":null,"completeHistoryEstablished":false})
}

async fn bindings_current(c: &Shared, bindings: &[(Source, String)]) -> bool {
    for (source, expected) in bindings {
        if connection(c, *source).await.as_deref() != Some(expected.as_str()) {
            return false;
        }
    }
    true
}

fn annotate(
    result: &mut Value,
    args: &Args,
    matched: bool,
    considered: usize,
    sources: Vec<Value>,
) {
    result["sourceCoverage"] = Value::Array(sources);
    result["catalogueEnrichment"] = json!(if args.use_catalogue() {
        "exactExternalIdOnly"
    } else {
        "cachedProviderMetadataOnly"
    });
    result["identityEvidence"] = if args.combined {
        json!({"scope":"perSource","selectionMethod":"seeSourceCoverage",
            "crossSourceIdentityVerified":false,"eventIdentityMatched":null,
            "providerAdminRoleVerified":false})
    } else if matches!(args.source, Source::Quven) {
        personal_quven::evidence()
    } else {
        identity_evidence(matched)
    };
    result["personalHistoryEstablished"] = json!(matched);
    result["serverWide"] = json!(false);
    result["completeHistoryEstablished"] = json!(false);
    result["absenceProvesUnwatched"] = json!(false);
    result["personalEventsConsidered"] = json!(considered);
    result["source"] = json!(if args.combined {
        "combined"
    } else {
        source_name(args.source)
    });
}

#[cfg(test)]
#[path = "mcp_timeline_tests.rs"]
mod timeline_tests;

#[cfg(test)]
#[path = "mcp_history_index_tests.rs"]
mod tests;
