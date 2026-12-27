use super::*;

pub(super) fn evidence() -> Value {
    json!({"scope":"profileScopedMcpKey","eventIdentityMatched":false,
        "otherAccountsIncluded":false,"selectionMethod":"quvenMcpKey",
        "providerAdminRoleVerified":false})
}

pub(super) async fn read(c: &Shared, args: &Args, profile: &IdentitySnapshot) -> Value {
    let unavailable = |reason: &str| {
        json!({"availability":"unavailable","reason":reason,"items":[],
        "serverWide":false,"personalHistoryEstablished":false,
        "absenceProvesUnwatched":false})
    };
    if args.page != 0 || args.resume {
        return unavailable("recentPageOnly");
    }
    let Ok(_permit) = c.gateway.history_scan.try_acquire() else {
        return unavailable("collectionBusy");
    };
    let revision = c
        .quven_mcp_revision
        .load(std::sync::atomic::Ordering::SeqCst);
    let Some(connection) = super::index::connection(c, Source::Quven).await else {
        return unavailable("personalConnectionUnavailable");
    };
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(12);
    let fetch = crate::quven::mcp::personal_history(c, &connection);
    let Ok(Ok(page)) = tokio::time::timeout_at(deadline, fetch).await else {
        return unavailable("personalHistoryUnavailable");
    };
    if c.quven_mcp_revision
        .load(std::sync::atomic::Ordering::SeqCst)
        != revision
        || super::index::connection(c, Source::Quven).await.as_deref() != Some(connection.as_str())
    {
        return unavailable("connectionChanged");
    }
    let mut result = project(Source::Quven, &page, 0);
    if result["availability"] == "unavailable" {
        return unavailable("invalidResponse");
    }
    let observed = result["items"].as_array().is_some_and(|v| !v.is_empty());
    if let Some(items) = result["items"].as_array() {
        let saved =
            super::index::store(c, profile, Source::Quven, &connection, items, 0, None).await;
        result["indexSaved"] = json!(saved);
    }
    if let Some(items) = result["items"].as_array_mut() {
        if args.enrich || args.genre.is_some() || !args.genres.is_empty() {
            catalogue::enrich(c, items, deadline, args, None).await;
        }
        result["filterCoverage"] = catalogue::filter_events(items, args);
    }
    if c.quven_mcp_revision
        .load(std::sync::atomic::Ordering::SeqCst)
        != revision
        || super::index::connection(c, Source::Quven).await.as_deref() != Some(connection.as_str())
    {
        return unavailable("connectionChanged");
    }
    result["serverWide"] = json!(false);
    result["personalHistoryEstablished"] = json!(observed);
    result["identityEvidence"] = evidence();
    result["nextPage"] = Value::Null;
    result["completeHistoryEstablished"] = json!(false);
    result["absenceProvesUnwatched"] = json!(false);
    result["filterScope"] = json!("recentPersonalEntries");
    result["source"] = json!("quven");
    result["totalSourceEvents"] = page["totalCount"].clone();
    result["invalidEntriesSkipped"] = page["invalidEntriesSkipped"].clone();
    result["recentPageOnly"] = json!(true);
    result
}
