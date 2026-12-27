//! Network collection separated from identity and index persistence.
use super::*;

pub(super) async fn read(c: &Shared, args: &Args, profile: &IdentitySnapshot) -> Value {
    if !profile.current(c) {
        return provider::unavailable("identityChanged");
    }
    let identity = &profile.identity;
    if matches!(args.source, Source::Quven) && !args.combined && !args.indexed && !args.group {
        return personal_quven::read(c, args, profile).await;
    }
    if args.combined {
        return index::read(c, identity, args, profile.revision).await;
    }
    if !matches!(args.source, Source::Quven) && !configured(identity, args.source) {
        return json!({"availability":"unavailable","items":[],"personalHistoryEstablished":false,
            "reason":"personalIdentityNotConfigured","serverWide":false,"absenceProvesUnwatched":false});
    }
    if args.indexed || args.group {
        return index::read(c, identity, args, profile.revision).await;
    }
    let Ok(_permit) = c.gateway.history_scan.try_acquire() else {
        return provider::unavailable("collectionBusy");
    };
    let Some(snapshot) = Snapshot::capture(c, args.source).await else {
        return provider::unavailable("connectionUnavailable");
    };
    let mut items = Vec::new();
    let start = if args.resume {
        index::cursor(c, identity, args.source).await
    } else {
        args.page
    };
    let mut next = Some(start);
    let mut pages_read = 0;
    let mut last = json!({"availability":"unavailable","items":[]});
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(12);
    let mut interrupted = false;
    for _ in 0..args.pages {
        let Some(page_number) = next else {
            break;
        };
        if !profile.current(c) {
            return provider::unavailable("identityChanged");
        }
        let offset = page_number * 50;
        let response = tokio::time::timeout_at(deadline, snapshot.page(c, identity, offset))
            .await
            .ok()
            .flatten();
        if !profile.current(c) {
            return provider::unavailable("identityChanged");
        }
        let Some(mut page) = response else {
            interrupted = true;
            break;
        };
        let next_offset = match args.source {
            Source::Plex | Source::Jellyfin => page["nextOffset"].as_u64(),
            Source::Quven => page["totalCount"]
                .as_u64()
                .filter(|total| offset + 50 < *total)
                .filter(|_| {
                    page["items"]
                        .as_array()
                        .is_some_and(|rows| rows.len() == 50)
                })
                .map(|_| offset + 50),
        };
        if matches!(args.source, Source::Plex) && !projection::valid_plex_page(&page, offset) {
            interrupted = true;
            break;
        }
        if let Some(rows) = page["items"].as_array_mut() {
            rows.retain(|row| match args.source {
                Source::Jellyfin => row["evidenceType"] == "userPlaybackSnapshot",
                Source::Plex => identity.matches_plex(row),
                Source::Quven => false, // MCP history is read through the dedicated personal path.
            });
        }
        let mut result = project(args.source, &page, offset);
        result["nextPage"] = json!(next_offset.map(|n| n / 50));
        if result["availability"] == "unavailable" {
            interrupted = true;
            break;
        }
        if let Some(rows) = result["items"].as_array_mut() {
            items.append(rows);
        }
        next = result["nextPage"].as_u64().filter(|n| *n > page_number);
        pages_read += 1;
        last = result;
        if next.is_some_and(|n| n > MAX_PAGE) {
            last["sourcePageLimitReached"] = json!(true);
            interrupted = true;
            break;
        }
    }
    if !snapshot.current(c).await {
        return provider::unavailable("connectionChanged");
    }
    let matched_identity = !items.is_empty();
    let index_saved = pages_read > 0
        && index::store(
            c,
            profile,
            args.source,
            &snapshot.connection,
            &items,
            start,
            next,
        )
        .await;
    last["indexSaved"] = json!(index_saved);
    projection::remove_private_event_refs(&mut items);
    let requested = args.enrich || args.genre.is_some() || !args.genres.is_empty();
    let (movies, series) = if requested {
        let plex_binding = matches!(args.source, Source::Plex)
            .then_some((snapshot.connection.as_str(), profile.revision));
        catalogue::enrich(c, &mut items, deadline, args, plex_binding).await
    } else {
        catalogue::fill_missing_genres(&mut items);
        (false, false)
    };
    if !snapshot.current(c).await {
        return provider::unavailable("connectionChanged");
    }
    last["filterCoverage"] = catalogue::filter_events(&mut items, args);
    last["items"] = json!(items);
    last["serverWide"] = json!(false);
    last["personalHistoryEstablished"] = json!(matched_identity);
    last["identityEvidence"] = identity_evidence(matched_identity);
    last["source"] = json!(source_name(args.source));
    last["totalSourceEvents"] = Value::Null;
    last["coverage"] = Value::Null;
    last["offset"] = json!(start * 50);
    last["nextPage"] = if last["sourcePageLimitReached"] == true {
        Value::Null
    } else {
        json!(next)
    };
    last["pagesRead"] = json!(pages_read);
    last["interrupted"] = json!(interrupted);
    last["filterScope"] = json!("scannedSourcePages");
    last["dateFilterSemantics"] = json!("UTC-calendar-date");
    last["matchedEventsInScannedPages"] = json!(last["items"].as_array().map_or(0, Vec::len));
    last["absenceProvesUnwatched"] = json!(false);
    last["resultsMayRepeatAcrossSources"] = json!(true);
    last["catalogueEnrichment"] = json!(if requested {
        "exactExternalIdOnly"
    } else {
        "notRequested"
    });
    last["genreFilterRequiresCatalogue"] = json!(args.genre.is_some() || !args.genres.is_empty());
    last["catalogueSourcesAvailable"] = json!({
        "radarr":movies,"sonarr":series
    });
    last
}
