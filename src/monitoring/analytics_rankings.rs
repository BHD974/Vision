use super::*;

pub(super) fn read(
    db: &rusqlite::Connection,
    scopes: &[(String, String)],
    since: i64,
    now: i64,
) -> rusqlite::Result<Value> {
    let mut users = Vec::new();
    let mut platforms = Vec::new();
    for (source, server) in scopes {
        for (dimension, target) in [("user", &mut users), ("platform", &mut platforms)] {
            let mut stmt = db.prepare(
                "WITH events AS (
                    SELECT payload, CASE WHEN source='plex'
                        THEN json_extract(payload,'$.viewedAt')
                        ELSE unixepoch(json_extract(payload,'$.endedUtc')) END AS event_time
                    FROM playback_history WHERE source=?1 AND server=?2
                ), identities AS (
                    SELECT CASE WHEN ?3='user' AND ?1='plex'
                        THEN CASE WHEN json_type(payload,'$.accountId')='integer'
                            THEN cast(json_extract(payload,'$.accountId') AS TEXT) END
                        WHEN ?3='user' THEN json_extract(payload,'$.viewer.id')
                        WHEN ?1='quven' THEN json_extract(payload,'$.device.platform')
                        ELSE NULL END AS identity,
                    CASE WHEN ?3='user' AND ?1='plex'
                        THEN coalesce(json_extract(payload,'$.accountName'),json_extract(payload,'$.user'))
                        WHEN ?3='user' THEN json_extract(payload,'$.viewer.name')
                        ELSE json_extract(payload,'$.device.platform') END AS label
                    FROM events WHERE typeof(event_time) IN ('integer','real')
                        AND event_time BETWEEN ?4 AND ?5
                )
                SELECT max(label), count(*) FROM identities
                WHERE typeof(identity)='text' AND length(trim(identity)) BETWEEN 1 AND 256
                    AND typeof(label)='text' AND length(trim(label)) BETWEEN 1 AND 256
                GROUP BY identity ORDER BY count(*) DESC, max(label), identity LIMIT 10",
            )?;
            let rows = stmt.query_map(
                rusqlite::params![source, server, dimension, since, now],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, u64>(1)?)),
            )?;
            for row in rows {
                let (label, count) = row?;
                target.push(json!({"source":source,"label":label,"count":count}));
            }
        }
    }
    Ok(json!({"users":users,"platforms":platforms}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rankings_keep_sources_separate_and_skip_unknown_platforms() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE playback_history(source TEXT,server TEXT,event TEXT,payload TEXT,observed INTEGER);
            INSERT INTO playback_history VALUES
            ('plex','p','1','{\"accountId\":1,\"user\":\"Alex\",\"viewedAt\":1700000000}',0),
            ('quven','q','2','{\"viewer\":{\"id\":\"1\",\"name\":\"Alex\"},\"device\":{\"platform\":\"tvOS\"},\"endedUtc\":\"2023-11-14T22:13:20Z\"}',0),
            ('plex','old','3','{\"accountId\":1,\"user\":\"Alex\",\"viewedAt\":1700000000}',0);",
        ).unwrap();
        let scopes = vec![("plex".into(), "p".into()), ("quven".into(), "q".into())];
        let result = read(&db, &scopes, 1699990000, 1700010000).unwrap();
        assert_eq!(result["users"].as_array().unwrap().len(), 2);
        assert_eq!(result["users"][0]["count"], 1);
        assert_eq!(result["platforms"].as_array().unwrap().len(), 1);
        assert_eq!(result["platforms"][0]["label"], "tvOS");
    }
}
