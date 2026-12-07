use super::*;

#[test]
fn prowlarr_episode_titles_require_exact_marker_boundaries() {
    for title in [
        "Dragon.Ball.S01E02.1080p",
        "Dragon Ball 1x02 WEB",
        "S01E02 - Dragon Ball",
    ] {
        assert!(title_has_episode_marker(title, 1, 2), "{title}");
    }
    for title in [
        "Dragon.Ball.S01E03.1080p",
        "Dragon.Ball.S01E020.1080p",
        "Dragon.Ball.S11E02.1080p",
        "prefixS01E02suffix",
        "Dragon.Ball.S01.1080p",
    ] {
        assert!(!title_has_episode_marker(title, 1, 2), "{title}");
    }
    assert!(!title_has_episode_marker("S00E01", 0, 1));
}
#[test]
fn season_release_kind_never_confuses_episode_with_pack() {
    assert_eq!(season_release_kind("Show.S01E02.1080p", 1), "episode");
    assert_eq!(season_release_kind("Show.S01E103.1080p", 1), "episode");
    assert_eq!(season_release_kind("Show.S01.S01E02.1080p", 1), "episode");
    assert_eq!(season_release_kind("Show.S01.E02.1080p", 1), "episode");
    assert_eq!(season_release_kind("Show.S01-E02.1080p", 1), "episode");
    assert_eq!(season_release_kind("Show S01 E02 1080p", 1), "episode");
    assert_eq!(
        season_release_kind("Show.S01.1080p", 1),
        "possible_season_pack"
    );
    assert_eq!(season_release_kind("Show.S02.1080p", 1), "other");
}
#[test]
fn prowlarr_season_titles_require_correct_season_marker() {
    for title in [
        "Dragon.Ball.S01.1080p",
        "Dragon Ball S01E02 WEB",
        "S01 - Dragon Ball",
    ] {
        assert!(title_has_season_marker(title, 1), "{title}");
    }
    for title in [
        "Dragon.Ball.S02.1080p",
        "Dragon.Ball.S010.1080p",
        "prefixS01suffix",
        "Dragon.Ball.Season.1",
    ] {
        assert!(!title_has_season_marker(title, 1), "{title}");
    }
}
#[test]
fn episode_queries_are_bounded_and_disallow_specials() {
    assert_eq!(
        episode_query(" Dragon Ball ", 1, 2).as_deref(),
        Some("Dragon Ball S01E02")
    );
    assert_eq!(
        episode_query("Series", 12, 104).as_deref(),
        Some("Series S12E104")
    );
    assert!(episode_query("Series", 0, 1).is_none());
    assert!(episode_query("Series", 1, 0).is_none());
    assert!(episode_query("Series", 1000, 1).is_none());
    assert!(episode_query("", 1, 1).is_none());
}
#[test]
fn season_queries_are_bounded_and_normalized() {
    assert_eq!(
        season_query("  Dragon Ball  ", 1).as_deref(),
        Some("Dragon Ball S01")
    );
    assert_eq!(season_query("Series", 0).as_deref(), Some("Series S00"));
    assert_eq!(season_query("Series", 12).as_deref(), Some("Series S12"));
    assert!(season_query("", 1).is_none());
    assert!(season_query("Series", 1000).is_none());
}
#[test]
fn release_identity_keeps_title_and_indexer_boundaries() {
    let a = json!({"indexer": "Track:er", "title": "Film"});
    let b = json!({"indexer": "Track", "title": "er:Film"});
    assert_ne!(release_identity(&a), release_identity(&b));
    assert_eq!(
        release_identity(&a),
        release_identity(&json!({
            "indexer": " TRACK:ER ", "title": "film"
        }))
    );
}

#[test]
fn prowlarr_replay_accepts_repeats_and_detects_later_conflicts() {
    let input = VerifyProwlarrRelease {
        guid: "g1".into(),
        indexer_id: 7,
        title: "Film".into(),
        size: 100,
        indexer: Some("Tracker".into()),
    };
    let release = json!({
        "guid": "g1", "indexerId": 7, "indexer": "Tracker", "title": "Film",
        "size": 100, "protocol": 2, "seeders": 5
    });
    let mut verified = None;
    assert!(record_prowlarr_match(&mut verified, &[], &input).is_ok());
    assert!(verified.is_none());
    assert!(record_prowlarr_match(&mut verified, std::slice::from_ref(&release), &input).is_ok());
    assert!(record_prowlarr_match(&mut verified, std::slice::from_ref(&release), &input).is_ok());
    assert_eq!(verified.as_ref(), Some(&release));
    for (field, value) in [
        ("title", json!("Other Film")),
        ("size", json!(200)),
        ("indexer", json!("Other Tracker")),
        ("seeders", json!(0)),
    ] {
        let mut conflicting = release.clone();
        conflicting[field] = value;
        assert!(
            record_prowlarr_match(&mut verified, &[conflicting], &input).is_err(),
            "{field}"
        );
    }
    assert!(record_prowlarr_match(&mut verified, &[release.clone(), release], &input).is_err());
}

#[test]
fn grab_selection_checks_fresh_title_and_indexer_and_accepts_legacy_requests() {
    let input: GrabRelease = serde_json::from_value(json!({
        "guid": "g1", "indexer_id": 7, "confirm": true,
        "selection": {"title": "Film", "indexer": "Tracker"}
    }))
    .unwrap();
    let selection = input.selection.unwrap();
    assert!(selection.matches(&json!({"title": "Film", "indexer": "Tracker"})));
    assert!(!selection.matches(&json!({"title": "Other Film", "indexer": "Tracker"})));
    assert!(!selection.matches(&json!({"title": "Film", "indexer": "Other Tracker"})));
    let legacy: GrabRelease = serde_json::from_value(json!({
        "guid": "g1", "indexer_id": 7, "confirm": true
    }))
    .unwrap();
    assert!(legacy.selection.is_none());
}

#[test]
fn radarr_prowlarr_counterpart_uses_same_case_insensitive_identity() {
    let prowlarr = json!({"title":"  Anime.Movie.1080p  ","indexer":" INDEXER "});
    let releases = json!([{"title":"anime.movie.1080p","indexer":"indexer",
        "movieId":42,"guid":"radarr-guid","indexerId":7,"seeders":4}]);
    let found = matching_radarr_counterpart(&releases, &prowlarr, 42);
    assert_eq!(
        found.and_then(|r| r.get("guid")).and_then(Value::as_str),
        Some("radarr-guid")
    );
    assert!(matching_radarr_counterpart(&releases, &prowlarr, 43).is_none());
    let ambiguous = json!([releases[0], releases[0]]);
    assert!(matching_radarr_counterpart(&ambiguous, &prowlarr, 42).is_none());
}

#[test]
fn prowlarr_special_degraded_comparison_is_read_only() {
    let candidate = json!({"title":"OVA 1080p","indexer":"Example",
        "guid":"prowlarr-guid","indexerId":9,"grabAvailable":false});
    let mut unavailable = vec![candidate.clone()];
    annotate_special_counterparts(&mut unavailable, None, 10, 20);
    assert_eq!(unavailable[0]["sonarrCounterpartAvailable"], false);
    assert_eq!(unavailable[0]["grabAvailable"], false);
    assert!(unavailable[0].get("sonarrGuid").is_none());
    let matching = json!({"title":"OVA 1080p","indexer":"Example",
        "guid":"sonarr-guid","indexerId":7,"episodeId":20,"protocol":"torrent","seeders":3});
    let mut available = vec![candidate];
    annotate_special_counterparts(&mut available, Some(&[matching]), 10, 20);
    assert_eq!(available[0]["sonarrCounterpartAvailable"], true);
    assert_eq!(available[0]["sonarrGuid"], "sonarr-guid");
    assert_eq!(available[0]["grabAvailable"], false);
}

#[test]
fn prowlarr_special_counterpart_rejects_duplicate_sonarr_grab_identity() {
    let candidate = json!({"title":"OVA 1080p","indexer":"Example"});
    let first = json!({"title":"OVA 1080p","indexer":"Example",
        "episodeId":20,"guid":"shared","indexerId":7,"protocol":"torrent","seeders":5});
    let other = json!({"title":"Different 1080p","indexer":"Example",
        "episodeId":21,"guid":"shared","indexerId":7,"protocol":"torrent","seeders":5});
    assert!(unique_sonarr_counterpart(std::slice::from_ref(&first), &candidate, 10, 20).is_some());
    assert!(unique_sonarr_counterpart(&[first, other], &candidate, 10, 20).is_none());
}

#[test]
fn cross_source_counterparts_reject_duplicate_titles_from_other_media() {
    let candidate = json!({"title":"Shared 1080p","indexer":"Example"});
    let correct = json!({"title":"Shared 1080p","indexer":"Example",
        "movieId":42,"episodeId":20,"guid":"g1","indexerId":7,"protocol":"torrent","seeders":5});
    let other = json!({"title":"Shared 1080p","indexer":"Example",
        "movieId":99,"episodeId":21,"guid":"g2","indexerId":7,"protocol":"torrent","seeders":5});
    assert!(
        matching_radarr_counterpart(&json!([correct.clone(), other.clone()]), &candidate, 42)
            .is_none()
    );
    assert!(unique_sonarr_counterpart(&[correct, other], &candidate, 10, 20).is_none());
}

#[test]
fn prowlarr_verification_rejects_duplicate_identity_before_seed_filtering() {
    let seeded = json!({"guid":"same","indexerId":7,"title":"OVA","size":1234,
        "protocol":"torrent","seeders":5});
    let unseeded = json!({"guid":"same","indexerId":7,"title":"OVA","size":1234,
        "protocol":"torrent","seeders":0});
    assert!(matching_prowlarr_release(&json!([seeded.clone()]), "same", 7, "OVA", 1234).is_some());
    assert!(
        matching_prowlarr_release(&json!([unseeded.clone()]), "same", 7, "OVA", 1234).is_none()
    );
    assert!(
        matching_prowlarr_release(&json!([seeded, unseeded]), "same", 7, "OVA", 1234).is_none()
    );
}

#[test]
fn cross_source_counterparts_reject_duplicate_titles_before_eligibility_filtering() {
    let candidate = json!({"title":"OVA 1080p","indexer":"Example"});
    let seeded = json!({"title":"OVA 1080p","indexer":"Example","movieId":42,
        "episodeId":20,"guid":"g1","indexerId":7,"protocol":"torrent","seeders":5});
    let unseeded = json!({"title":"OVA 1080p","indexer":"Example","movieId":42,
        "episodeId":20,"guid":"g2","indexerId":7,"protocol":"torrent","seeders":0});
    assert!(matching_radarr_counterpart(&json!([seeded.clone()]), &candidate, 42).is_some());
    assert!(matching_radarr_counterpart(
        &json!([seeded.clone(), unseeded.clone()]),
        &candidate,
        42
    )
    .is_none());
    assert!(unique_sonarr_counterpart(std::slice::from_ref(&seeded), &candidate, 10, 20).is_some());
    assert!(unique_sonarr_counterpart(&[seeded, unseeded], &candidate, 10, 20).is_none());
}

#[test]
fn manual_grab_rejects_duplicate_identity_even_if_one_has_zero_seeders() {
    let seeded = json!({"guid":"same","indexerId":7,"protocol":"torrent","seeders":5});
    let unseeded = json!({"guid":"same","indexerId":7,"protocol":"torrent","seeders":0});
    assert!(matching_allowed_release(&json!([seeded.clone()]), "same", 7).is_some());
    assert!(matching_allowed_release(&json!([unseeded.clone()]), "same", 7).is_none());
    assert!(matching_allowed_release(&json!([seeded, unseeded]), "same", 7).is_none());
}

#[test]
fn missing_sonarr_season_metadata_requires_explicit_episode_association() {
    assert!(episode_requires_explicit_association(
        &json!({"seasonNumber":0})
    ));
    assert!(!episode_requires_explicit_association(
        &json!({"seasonNumber":2})
    ));
    assert!(episode_requires_explicit_association(&json!({})));
    assert!(episode_requires_explicit_association(
        &json!({"seasonNumber":"0"})
    ));
    assert!(episode_requires_explicit_association(
        &json!({"seasonNumber":null})
    ));
}
