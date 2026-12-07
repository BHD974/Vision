use super::*;

#[test]
fn special_search_queries_preserve_multilingual_titles_and_order() {
    let alternates = vec![
        "進撃の巨人".to_string(),
        "Attack on Titan".to_string(),
        "L'Attaque des Titans".to_string(),
    ];
    let queries = special_search_queries("Lost Girls", "Shingeki no Kyojin", &alternates);
    assert_eq!(
        queries,
        vec![
            "Lost Girls",
            "Shingeki no Kyojin Lost Girls",
            "Shingeki no Kyojin",
            "進撃の巨人 Lost Girls",
            "Attack on Titan Lost Girls",
            "進撃の巨人",
            "Attack on Titan",
            "L'Attaque des Titans"
        ]
    );
    assert_eq!(queries.len(), 8);
}

#[test]
fn special_search_queries_deduplicate_case_and_reject_empty_and_oversized() {
    let alternates = vec![
        "MY SERIES".to_string(),
        "  ".to_string(),
        "My Series".to_string(),
        "X".repeat(201),
        "別名".to_string(),
    ];
    let queries = special_search_queries("  OVA  ", "My Series", &alternates);
    assert_eq!(queries, vec!["OVA", "My Series OVA", "My Series", "別名"]);
    assert!(queries.iter().all(|q| !q.is_empty() && q.len() <= 200));
}

#[test]
fn special_search_queries_trim_alternates_before_combining() {
    let alternates = vec![
        "  日本語タイトル  ".to_string(),
        " English Title ".to_string(),
    ];
    let queries = special_search_queries("  OVA  ", "  Main Series  ", &alternates);
    assert_eq!(
        queries,
        vec![
            "OVA",
            "Main Series OVA",
            "Main Series",
            "日本語タイトル OVA",
            "English Title OVA",
            "日本語タイトル",
            "English Title"
        ]
    );
    assert!(queries.iter().all(|query| !query.contains("  ")));
}

#[test]
fn special_search_queries_do_not_exhaust_budget_with_alternates() {
    let alternates = (0..40)
        .map(|n| format!("Alternate {n}"))
        .collect::<Vec<_>>();
    let queries = special_search_queries("Episode", "Main Series", &alternates);
    assert_eq!(
        &queries[..3],
        ["Episode", "Main Series Episode", "Main Series"]
    );
    assert!(queries.iter().take(8).any(|q| q == "Alternate 0"));
    assert!(queries.iter().take(8).any(|q| q == "Alternate 1 Episode"));
}

#[test]
fn special_episode_number_clue_requires_exact_token() {
    assert!(special_episode_number_clue("Series.S00E01.1080p", 1));
    assert!(special_episode_number_clue("Series.0x01.Special", 1));
    assert!(special_episode_number_clue("Series.S00E1.1080p", 1));
    assert!(special_episode_number_clue("Series.S00.E01.1080p", 1));
    assert!(special_episode_number_clue("Series.S00.E.01.1080p", 1));
    assert!(special_episode_number_clue("Series.0.x.01.Special", 1));
    assert!(special_episode_number_clue("Series.S00E100.Special", 100));
    assert!(!special_episode_number_clue("Series.S00E010.1080p", 1));
    assert!(!special_episode_number_clue("Series.S01E01.1080p", 1));
    assert!(!special_episode_number_clue("Series.OVA.01.1080p", 1));
    assert!(!special_episode_number_clue("Series.E01.1080p", 1));
    assert!(!special_episode_number_clue("Series.S00E01extra.1080p", 1));
    assert!(!special_episode_number_clue("Series.S00E01.1080p", 2));
    assert!(!special_episode_number_clue("Series.S00E01.1080p", 0));
}

#[test]
fn special_title_clues_recognize_episode_and_alternate_series_titles() {
    let alternatives = vec![
        "Shingeki no Kyojin".to_string(),
        "L'Attaque des Titans".to_string(),
    ];
    let clues = special_title_clues(
        "Shingeki.no.Kyojin.Lost.Girls.1080p",
        "Lost Girls",
        "Attack on Titan",
        &alternatives,
    );
    assert!(clues.contains(&"episode_title"));
    assert!(clues.contains(&"alternate_series_title"));
    assert!(!clues.contains(&"series_title"));
}

#[test]
fn special_title_clues_accept_common_release_separators_and_unicode() {
    let alternatives = vec!["L’Attaque des Titans".to_string()];
    let clues = special_title_clues(
        "[L’Attaque_des_Titans] - Lost-Girls (1080p)",
        "Lost Girls",
        "Attack on Titan",
        &alternatives,
    );
    assert!(clues.contains(&"episode_title"));
    assert!(clues.contains(&"alternate_series_title"));
    let japanese = vec!["進撃の巨人".to_string()];
    let clues = special_title_clues(
        "[進撃の巨人] Lost.Girls",
        "Lost Girls",
        "Attack on Titan",
        &japanese,
    );
    assert!(clues.contains(&"alternate_series_title"));
}

#[test]
fn special_title_clues_reject_substring_and_short_title_false_positives() {
    let empty: Vec<String> = vec![];
    assert!(special_title_clues(
        "Specialized.Documentary.2026",
        "Special",
        "Another Series",
        &empty
    )
    .is_empty());
    assert!(
        special_title_clues("An.Entirely.Unrelated.Movie", "OVA", "Series Title", &empty)
            .is_empty()
    );
    assert!(special_title_clues("Superman.2026", "Man", "Series Title", &empty).is_empty());
}

#[test]
fn special_title_clues_recognize_primary_series_without_episode_match() {
    let empty: Vec<String> = vec![];
    let clues = special_title_clues(
        "Attack.on.Titan.The.Final.Chapters",
        "Unknown Special",
        "Attack on Titan",
        &empty,
    );
    assert_eq!(clues, vec!["series_title"]);
}

#[test]
fn release_identity_ignores_hash_size_and_protocol() {
    let a = json!({"indexer":"Index A","title":"Film.2026.1080p","size":100,"infoHash":"aaa","protocol":"torrent"});
    let b = json!({"indexer":"index a","title":"film.2026.1080p","size":200,"infoHash":"bbb","protocol":"usenet"});
    assert_eq!(release_identity(&a), release_identity(&b));
    assert_ne!(
        release_identity(&a),
        release_identity(&json!({"indexer":"Index B","title":"Film.2026.1080p"}))
    );
    assert_ne!(
        release_identity(&a),
        release_identity(&json!({"indexer":"Index A","title":"Film.2026.2160p"}))
    );
}

#[test]
fn radarr_counterpart_requires_exact_unambiguous_match() {
    let p = json!({"title":"Film.2026.1080p","size":1024,"indexer":"Index A","protocol":2,"infoHash":"ABC123"});
    let r = json!({"title":"Film.2026.1080p","size":9999,"indexer":"Index A","protocol":"torrent","guid":"radarr-guid","indexerId":5,"seeders":2,"infoHash":"different"});
    assert!(matching_radarr_counterpart(&json!([r.clone()]), &p, 42).is_some());
    assert!(matching_radarr_counterpart(&json!([r.clone(), r.clone()]), &p, 42).is_none());
    let other_indexer =
        json!([{"title":"Film.2026.1080p","indexer":"Index B","guid":"radarr-guid","indexerId":5}]);
    assert!(matching_radarr_counterpart(&other_indexer, &p, 42).is_none());
    let other_title =
        json!([{"title":"Film.2026.2160p","indexer":"Index A","guid":"radarr-guid","indexerId":5}]);
    assert!(matching_radarr_counterpart(&other_title, &p, 42).is_none());
    let wrong_movie = json!([{"title":"Film.2026.1080p","indexer":"Index A","guid":"radarr-guid","indexerId":5,"movieId":99}]);
    assert!(matching_radarr_counterpart(&wrong_movie, &p, 42).is_none());
    assert!(matching_radarr_counterpart(&wrong_movie, &p, 99).is_some());
    let unseeded = json!([{"title":"Film.2026.1080p","indexer":"Index A","guid":"radarr-guid","indexerId":5,"protocol":"torrent","seeders":0}]);
    assert!(matching_radarr_counterpart(&unseeded, &p, 42).is_none());
}

#[test]
fn prowlarr_matching_requires_exact_unique_release_and_seeders() {
    let entries = json!([
        {"guid":"g1","indexerId":7,"title":"Film.2026.1080p","size":1024,"protocol":2,"seeders":5},
        {"guid":"g2","indexerId":7,"title":"Film.2026.2160p","size":2048,"protocol":2,"seeders":0}
    ]);
    assert!(matching_prowlarr_release(&entries, "g1", 7, "Film.2026.1080p", 1024).is_some());
    assert!(matching_prowlarr_release(&entries, "g1", 7, "Film.2026.1080p", 2048).is_none());
    assert!(matching_prowlarr_release(&entries, "g1", 8, "Film.2026.1080p", 1024).is_none());
    assert!(matching_prowlarr_release(&entries, "g2", 7, "Film.2026.2160p", 2048).is_none());
    let duplicate = json!([entries[0].clone(), entries[0].clone()]);
    assert!(matching_prowlarr_release(&duplicate, "g1", 7, "Film.2026.1080p", 1024).is_none());
}

#[test]
fn prowlarr_protocol_handles_numeric_and_string_values() {
    assert_eq!(prowlarr_protocol(Some(&json!(1))), Some("usenet"));
    assert_eq!(prowlarr_protocol(Some(&json!(2))), Some("torrent"));
    assert_eq!(prowlarr_protocol(Some(&json!("Torrent"))), Some("torrent"));
    assert_eq!(prowlarr_protocol(Some(&json!(99))), None);
}

#[test]
fn prowlarr_discovery_preserves_distinct_records_with_the_same_title_and_indexer() {
    let first = json!({"title":"Film","indexer":"Example","indexerId":5,
        "guid":"first","size":100,"protocol":"torrent","infoHash":"hash"});
    let mut releases = Vec::new();
    let mut seen = HashSet::new();
    record_prowlarr_discovery(&mut releases, &mut seen, first.clone());
    record_prowlarr_discovery(&mut releases, &mut seen, first.clone());
    assert_eq!(releases.len(), 1);
    for (field, value) in [
        ("guid", json!("other")),
        ("size", json!(200)),
        ("indexerId", json!(6)),
        ("infoHash", json!("other-hash")),
    ] {
        let mut variant = first.clone();
        variant[field] = value;
        record_prowlarr_discovery(&mut releases, &mut seen, variant);
    }
    assert_eq!(releases.len(), 5);
}

#[test]
fn prowlarr_collisions_block_arr_counterparts_without_hiding_either_release() {
    let first = json!({"title":"Film","indexer":"Example","indexerId":5,
        "guid":"one","size":100,"protocol":"torrent"});
    let second = json!({"title":"FILM","indexer":"Example","indexerId":5,
        "guid":"two","size":200,"protocol":"torrent"});
    let mut candidates = ProwlarrCounterpartCandidates::default();
    candidates.record("film", &first);
    candidates.record("film", &first);
    assert!(!candidates.contains_conflict(&first));
    candidates.record("film", &second);
    assert!(candidates.contains_conflict(&first));
    assert!(candidates.contains_conflict(&second));

    let matching = json!({"title":"Film","indexer":"Example","indexerId":7,
        "guid":"sonarr","episodeId":20});
    let mut conflicting_guid = first.clone();
    conflicting_guid["title"] = json!("Different title");
    let mut releases = [first, second, conflicting_guid];
    annotate_special_counterparts(&mut releases, Some(&[matching]), 10, 20);
    for release in releases {
        assert_eq!(release["prowlarrCounterpartAmbiguous"], true);
        assert_eq!(release["sonarrCounterpartAvailable"], false);
        assert!(release.get("sonarrGuid").is_none());
    }
}

#[test]
fn interactive_grab_allows_manually_selected_rejected_releases() {
    let releases = json!([
        {"guid":"a","indexerId":12,"movieId":42,"rejected":false},
        {"guid":"b","indexerId":12,"movieId":42,"rejected":true},
        {"guid":"c","indexerId":12,"movieId":43,"rejected":false},
        {"guid":"d","indexerId":12,"movieId":42},
        {"guid":"e","indexerId":12,"rejected":false}
    ]);
    assert!(matching_allowed_release(&releases, "a", 12).is_some());
    assert!(matching_allowed_release(&releases, "a", 13).is_none());
    assert!(matching_allowed_release(&releases, "b", 12).is_some());
    assert!(matching_allowed_release(&releases, "d", 12).is_some());
    assert!(matching_allowed_release(&releases, "e", 12).is_some());
    assert!(matching_allowed_release(&releases, "c", 12).is_some_and(|r| r["movieId"] == 43));
}

#[test]
fn special_grab_requires_explicit_episode_association() {
    let unknown = json!({"title":"OVA","seriesId":7});
    assert!(!sonarr_release_matches_episode(&unknown, 7, 91, true));
    assert!(sonarr_release_matches_episode(&unknown, 7, 91, false));
    let associated = json!({"episodeIds":[91],"seriesId":7});
    assert!(sonarr_release_matches_episode(&associated, 7, 91, true));
    assert!(!sonarr_release_matches_episode(&associated, 7, 92, true));
    let wrong_series = json!({"episodeId":91,"seriesId":8});
    assert!(!sonarr_release_matches_episode(&wrong_series, 7, 91, true));
    let conflicting = json!({"episodeId":91,"episodeIds":[92],"seriesId":7});
    assert!(!sonarr_release_matches_episode(&conflicting, 7, 91, true));
}

#[test]
fn special_prowlarr_counterpart_requires_unique_title_indexer_and_episode() {
    let candidate =
        json!({"title":"Anime.OVA.1080p","indexer":"Anime Indexer","guid":"prowlarr-guid"});
    let releases = vec![
        json!({"title":"Anime.OVA.1080p","indexer":"Anime Indexer","guid":"sonarr-guid","indexerId":4,"episodeIds":[91],"protocol":"torrent","seeders":2}),
        json!({"title":"Anime.OVA.1080p","indexer":"Other Indexer","guid":"other","indexerId":5,"episodeIds":[91]}),
    ];
    assert_eq!(
        unique_sonarr_counterpart(&releases, &candidate, 7, 91).unwrap()["guid"],
        "sonarr-guid"
    );
    assert!(unique_sonarr_counterpart(&releases, &candidate, 7, 92).is_none());
    let duplicates = vec![releases[0].clone(), releases[0].clone()];
    assert!(unique_sonarr_counterpart(&duplicates, &candidate, 7, 91).is_none());
    let zero = vec![
        json!({"title":"Anime.OVA.1080p","indexer":"Anime Indexer","guid":"zero","indexerId":4,"episodeIds":[91],"protocol":"torrent","seeders":0}),
    ];
    assert!(unique_sonarr_counterpart(&zero, &candidate, 7, 91).is_none());
}

#[test]
fn interactive_grab_rejects_ambiguous_release_identities() {
    let releases = json!([
        {"guid":"duplicate","indexerId":12,"title":"Episode A"},
        {"guid":"duplicate","indexerId":12,"title":"Episode B"},
        {"guid":"unique","indexerId":12,"title":"Episode C"}
    ]);
    assert!(matching_allowed_release(&releases, "duplicate", 12).is_none());
    assert!(matching_allowed_release(&releases, "unique", 12).is_some());
    assert!(matching_allowed_release(&releases, "unique", 13).is_none());
}

#[test]
fn interactive_grab_rejects_zero_seed_torrents_but_allows_usenet_and_unknown_counts() {
    let releases = json!([
        {"guid":"zero","indexerId":12,"rejected":false,"protocol":"torrent","seeders":0},
        {"guid":"seeded","indexerId":12,"rejected":false,"protocol":"torrent","seeders":3},
        {"guid":"unknown","indexerId":12,"rejected":false,"protocol":"torrent"},
        {"guid":"usenet","indexerId":12,"rejected":false,"protocol":"usenet","seeders":0}
    ]);
    assert!(matching_allowed_release(&releases, "zero", 12).is_none());
    for guid in ["seeded", "unknown", "usenet"] {
        assert!(
            matching_allowed_release(&releases, guid, 12).is_some(),
            "{guid}"
        );
    }
}
