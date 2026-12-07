use super::*;
#[test]
fn history_keys_require_native_identity() {
    assert_eq!(history_key("plex", &json!({})), None);
    let item = json!({"mediaId":"m","startedUtc":"a","endedUtc":"b"});
    assert_eq!(history_key("quven", &item), history_key("quven", &item));
    assert_ne!(
        history_key("quven", &item),
        history_key(
            "quven",
            &json!({"mediaId":"m","startedUtc":"a","endedUtc":"c"})
        )
    );
}

#[test]
fn unknown_bandwidth_and_quven_state_are_not_zero() {
    let q = counts(&[json!({"isTranscoding":true})], false);
    assert_eq!(q.sessions, 1);
    assert_eq!(q.transcodes, Some(1));
    assert_eq!(q.playing, None);
    assert_eq!(q.bandwidth_kbps, None);
    let unknown = counts(
        &[json!({"playbackMethod":"FutureMode","isTranscoding":false})],
        false,
    );
    assert_eq!(unknown.transcodes, None);
    let p = counts(&[json!({"state":"paused","bandwidthKbps":0})], true);
    assert_eq!(p.paused, Some(1));
    assert_eq!(p.transcodes, None);
    assert_eq!(counts(&[], true).transcodes, Some(0));
    assert_eq!(p.bandwidth_kbps, Some(0));
}

#[test]
fn archived_events_refresh_catalogue_metadata_without_duplicate_events() {
    let db = rusqlite::Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE playback_history (
            source TEXT, server TEXT, event TEXT, payload TEXT, observed INTEGER,
            PRIMARY KEY(source,server,event)
        );",
    )
    .unwrap();
    let sql = "INSERT INTO playback_history(source,server,event,payload,observed)
               VALUES ('quven','server','event',?1,?2)
               ON CONFLICT(source,server,event) DO UPDATE SET
               payload = json_patch(playback_history.payload, excluded.payload)
               WHERE excluded.observed >= playback_history.observed";
    db.execute(
        sql,
        rusqlite::params![r#"{"tmdbId":null,"viewer":{"id":"old"}}"#, 1],
    )
    .unwrap();
    db.execute(sql, rusqlite::params![r#"{"tmdbId":42,"viewer":null}"#, 2])
        .unwrap();
    let payload: String = db
        .query_row("SELECT payload FROM playback_history", [], |row| row.get(0))
        .unwrap();
    let value: Value = serde_json::from_str(&payload).unwrap();
    assert_eq!(value["tmdbId"], 42);
    assert!(value["viewer"].is_null());
}
