use super::*;

const VALID_DAYS: [u64; 4] = [7, 30, 90, 365];

#[derive(Deserialize)]
pub(crate) struct AnalyticsQuery {
    source: Option<String>,
    days: Option<u64>,
    offset_minutes: Option<i32>,
}

fn media_kind(kind: &str) -> &'static str {
    match kind.to_ascii_lowercase().as_str() {
        "movie" | "film" | "movies" => "movies",
        "episode" | "show" | "shows" | "series" | "tvshow" | "tvshows" => "shows",
        "track" | "artist" | "album" | "music" | "song" => "music",
        "audiobook" => "audiobooks",
        _ => "other",
    }
}

fn aggregate_events(
    db: &rusqlite::Connection,
    scopes: &[(String, String)],
    since: i64,
    now: i64,
    offset_minutes: i32,
) -> rusqlite::Result<Vec<Value>> {
    let mut hourly = std::collections::BTreeMap::<(String, String, String), u64>::new();
    let mut stmt = db.prepare(
        "SELECT strftime('%Y-%m-%dT%H', event_time + ?5 * 60, 'unixepoch') AS day,
                lower(coalesce(json_extract(payload,'$.type'),json_extract(payload,'$.kind'),'')) AS kind,
                count(*)
         FROM (
            SELECT source, payload,
                CASE WHEN source='plex'
                    THEN CASE WHEN json_type(payload,'$.viewedAt') IN ('integer','real')
                        THEN json_extract(payload,'$.viewedAt') ELSE NULL END
                    ELSE unixepoch(json_extract(payload,'$.endedUtc')) END AS event_time
            FROM playback_history WHERE source=?1 AND server=?2
         )
         WHERE event_time >= ?3 AND event_time <= ?4
         GROUP BY day, kind ORDER BY day",
    )?;
    for (source, server) in scopes {
        let rows = stmt.query_map(
            rusqlite::params![source, server, since, now, offset_minutes],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, u64>(2)?,
                ))
            },
        )?;
        for row in rows {
            let (day, kind, count) = row?;
            *hourly
                .entry((day, source.clone(), media_kind(&kind).to_owned()))
                .or_default() += count;
        }
    }
    Ok(hourly.into_iter().map(|((date_hour, source, kind), count)| {
        json!({"date":&date_hour[..10],"hour":date_hour[11..].parse::<u8>().ok(),"source":source,"kind":kind,"count":count})
    }).collect())
}

#[path = "analytics_rankings.rs"]
mod rankings;

/// Provides bounded-window playback aggregates from the existing local archive.
///
/// # Errors
/// Returns an API error for invalid filters, unavailable sources or a failed local database read.
pub(crate) async fn analytics(
    State(c): State<Shared>,
    axum::extract::Query(query): axum::extract::Query<AnalyticsQuery>,
) -> Result<Json<Value>, ApiError> {
    let source = query.source.as_deref().unwrap_or("all");
    if !matches!(source, "all" | "plex" | "quven") {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Source de statistiques invalide",
        ));
    }
    let days = query.days.unwrap_or(30);
    if !VALID_DAYS.contains(&days) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Période de statistiques invalide",
        ));
    }
    let offset_minutes = query.offset_minutes.unwrap_or(0);
    if !(-720..=840).contains(&offset_minutes) {
        return Err(error(StatusCode::BAD_REQUEST, "Décalage horaire invalide"));
    }
    let mut scopes = Vec::new();
    if source != "quven" {
        if let Ok(Json(info)) = plex::overview(State(c.clone())).await {
            if let Some(server) = info["server"]["machineIdentifier"]
                .as_str()
                .filter(|s| !s.is_empty())
            {
                scopes.push(("plex".to_owned(), server.to_owned()));
            }
        }
    }
    if source != "plex" {
        if let Ok(info) = quven::server(State(c.clone())).await {
            if !info.0.server_id.is_empty() {
                scopes.push(("quven".to_owned(), info.0.server_id));
            }
        }
    }
    if scopes.is_empty() || (source != "all" && scopes[0].0 != source) {
        return Err(error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Serveur de statistiques indisponible",
        ));
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let since = now.saturating_sub((days * 86400) as i64);
    let available: Vec<String> = scopes.iter().map(|(name, _)| name.clone()).collect();
    let file = path(&c);
    let (items, rankings) = tokio::task::spawn_blocking(move || {
        let db = database(&file)?;
        let items = aggregate_events(&db, &scopes, since, now, offset_minutes)?;
        let rankings = rankings::read(&db, &scopes, since, now)?;
        Ok::<_, rusqlite::Error>((items, rankings))
    })
    .await
    .ok()
    .and_then(Result::ok)
    .ok_or_else(|| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Statistiques indisponibles",
        )
    })?;
    Ok(Json(json!({"schemaVersion":1,"days":days,"source":source,
        "availableSources":available,"coverage":"local_archive_not_exhaustive",
        "offsetMinutes":offset_minutes,"items":items,"rankings":rankings})))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_aggregates_ignore_other_servers_dates_and_unknown_types() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE playback_history (
            source TEXT, server TEXT, event TEXT, payload TEXT, observed INTEGER,
            PRIMARY KEY(source,server,event)
        )",
        )
        .unwrap();
        let data = [
            (
                "plex",
                "current",
                "1",
                r#"{"type":"movie","viewedAt":1700000000}"#,
            ),
            (
                "plex",
                "current",
                "2",
                r#"{"type":"audiobook","viewedAt":1700000000}"#,
            ),
            (
                "plex",
                "current",
                "3",
                r#"{"type":"FutureType","viewedAt":1700000000}"#,
            ),
            (
                "plex",
                "previous",
                "4",
                r#"{"type":"movie","viewedAt":1700000000}"#,
            ),
            (
                "plex",
                "current",
                "5",
                r#"{"type":"movie","viewedAt":1600000000}"#,
            ),
            (
                "plex",
                "current",
                "6",
                r#"{"type":"movie","viewedAt":"malformed"}"#,
            ),
            (
                "quven",
                "qserver",
                "7",
                r#"{"kind":"Movie","endedUtc":"2023-11-14T22:13:20Z"}"#,
            ),
        ];
        for (src, server, event, payload) in data {
            db.execute(
                "INSERT INTO playback_history VALUES (?1,?2,?3,?4,1700000000)",
                rusqlite::params![src, server, event, payload],
            )
            .unwrap();
        }
        let scopes = vec![
            ("plex".into(), "current".into()),
            ("quven".into(), "qserver".into()),
        ];
        let rows = aggregate_events(&db, &scopes, 1699990000, 1700010000, 0).unwrap();
        assert_eq!(rows.len(), 4);
        assert!(rows.iter().all(|row| row["hour"] == 22));
        let shifted = aggregate_events(&db, &scopes, 1699990000, 1700010000, 240).unwrap();
        assert!(shifted
            .iter()
            .all(|row| row["hour"] == 2 && row["date"] == "2023-11-15"));
        assert!(rows.iter().any(|row| row["source"] == "plex"
            && row["kind"] == "audiobooks"
            && row["count"] == 1));
        assert!(rows
            .iter()
            .any(|row| row["source"] == "quven" && row["kind"] == "movies" && row["count"] == 1));
        assert_eq!(
            rows.iter()
                .map(|row| row["count"].as_u64().unwrap())
                .sum::<u64>(),
            4
        );
        assert_eq!(media_kind("Song"), "music");
        assert_eq!(media_kind("not-a-type"), "other");
    }
}
