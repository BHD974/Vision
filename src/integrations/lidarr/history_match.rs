//! Conservative local Lidarr identity matching for personal playback.
use super::*;

pub(super) fn attach_artists(artists: &[Value], items: &mut [Value]) {
    let mut exact = std::collections::HashMap::new();
    let duplicates = duplicate_ids(artists);
    for artist in artists {
        if let Some(id) = identity(artist) {
            let local = artist["id"]
                .as_u64()
                .filter(|n| *n > 0 && !duplicates.contains(n));
            exact.entry(id).and_modify(|v| *v = None).or_insert(local);
        }
    }
    let mut index = std::collections::HashMap::new();
    let duplicates = duplicate_ids(artists);
    for artist in artists {
        if let Some(name) = artist["artistName"].as_str() {
            let key = name.trim().to_lowercase();
            let id = artist["id"]
                .as_u64()
                .filter(|n| *n > 0 && !duplicates.contains(n));
            index.entry(key).and_modify(|v| *v = None).or_insert(id);
        }
    }
    for item in items {
        let mbid = item["artistMusicBrainzId"].as_str().and_then(normalized_id);
        let (candidate, verified, evidence) = if let Some(id) = mbid {
            let candidate = exact.get(&id).copied().flatten();
            (candidate, candidate.is_some(), "musicBrainzId")
        } else {
            let candidate = item["artist"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .and_then(|name| index.get(&name.trim().to_lowercase()).copied().flatten());
            (candidate, false, "nameOnly")
        };
        item["lidarrArtistCandidate"] = json!(candidate);
        item["identityVerified"] = json!(verified);
        item["lidarrArtistEvidence"] = json!(evidence);
    }
}

/// Matches explicit artist IDs or unverified names against the local library only.
pub(crate) async fn link_artists(c: &Shared, items: &mut [Value]) -> &'static str {
    let Some(settings) = c.lidarr.read().await.clone() else {
        return "notConfigured";
    };
    let Ok(client) = ArrClient::new(&settings, c.network_policy).await else {
        return "unavailable";
    };
    let artists: Result<Vec<Value>, _> = client.get_json("/api/v1/artist", ERRORS).await;
    let Ok(artists) = artists else {
        return "unavailable";
    };
    let unchanged =
        c.lidarr.read().await.as_ref().is_some_and(|current| {
            current.url == settings.url && current.api_key == settings.api_key
        });
    if !unchanged {
        return "connectionChanged";
    }
    attach_artists(&artists, items);
    if items.iter().any(|item| item["identityVerified"] == true) {
        "localIdentityAndNameCandidates"
    } else {
        "localNameCandidates"
    }
}

#[cfg(test)]
#[test]
fn same_name_is_not_an_artist_identity() {
    let artists = [
        json!({"artistName":"One","id":1}),
        json!({"artistName":"ONE","id":2}),
        json!({"artistName":"Two","id":3}),
    ];
    let mut items = [json!({"artist":"one"}), json!({"artist":"two"})];
    attach_artists(&artists, &mut items);
    assert!(items[0]["lidarrArtistCandidate"].is_null());
    assert_eq!(items[1]["lidarrArtistCandidate"], 3);
    assert_eq!(items[1]["identityVerified"], false);
}

#[cfg(test)]
#[test]
fn exact_artist_id_beats_name_and_duplicate_ids_remain_unresolved() {
    let mbid = "12345678-1234-1234-1234-123456789abc";
    let unknown = "87654321-1234-1234-1234-123456789abc";
    let mut artists = vec![
        json!({"artistName":"Renamed","id":1,"foreignArtistId":mbid,"path":"private"}),
        json!({"artistName":"Original","id":2}),
    ];
    let event = json!({"artist":"Original","artistMusicBrainzId":mbid});
    let mut items = [
        event.clone(),
        json!({"artist":"Original","artistMusicBrainzId":unknown}),
        json!({"artist":"Original"}),
    ];
    attach_artists(&artists, &mut items);
    assert_eq!(items[0]["lidarrArtistCandidate"], 1);
    assert_eq!(items[0]["identityVerified"], true);
    assert!(items[1]["lidarrArtistCandidate"].is_null());
    assert_eq!(items[2]["lidarrArtistCandidate"], 2);
    assert_eq!(items[2]["identityVerified"], false);
    assert!(!json!(items).to_string().contains("private"));
    artists.push(json!({"artistName":"Duplicate","id":3,"foreignArtistId":mbid}));
    let mut rows = [event];
    attach_artists(&artists, &mut rows);
    assert!(rows[0]["lidarrArtistCandidate"].is_null());
    assert_eq!(rows[0]["identityVerified"], false);
}
