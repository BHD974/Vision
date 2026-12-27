use super::*;
use serde_json::json;

#[test]
fn delegation_is_explicit_and_never_covers_grabs_or_restarts() {
    let film = Operation::FilmAdd {
        tmdb_id: 42,
        root_folder_id: 1,
        quality_profile_id: 2,
        monitored: true,
    };
    let scopes = vec!["execute_radarr_add".into()];
    assert!(film.permits_delegation(&scopes));
    assert!(!film.permits_delegation(&["propose".into(), "mcp".into()]));
    assert!(!film.permits_delegation(&["execute_sonarr_add".into()]));
    let grab = Operation::MovieGrab {
        movie_id: 42,
        indexer_id: 1,
        release_guid: "example".into(),
    };
    let restart = Operation::ContainerRestart {
        environment_id: 1,
        container_id: "a".repeat(64),
    };
    for operation in [grab, restart] {
        assert!(operation.valid());
        assert!(!operation.permits_delegation(&scopes));
        assert!(operation.delegation_scope().is_none());
    }
}

#[test]
fn delegated_operations_require_exact_scope_and_valid_parameters() {
    let cases = [
        (
            json!({"operation":"series_add","tvdb_id":42,"root_folder_id":1,
            "quality_profile_id":2,"series_type":"anime","seasons":[1]}),
            "execute_sonarr_add",
        ),
        (
            json!({"operation":"artist_add",
            "musicbrainz_id":"12345678-1234-1234-1234-123456789abc",
            "root_folder_id":1,"quality_profile_id":2,"metadata_profile_id":3}),
            "execute_lidarr_add",
        ),
        (
            json!({"operation":"movie_request","tmdb_id":42,"account_id":1,
            "destination_id":2,"root_folder":"/media/movies","is_4k":false}),
            "execute_seerr_request",
        ),
    ];
    for (input, scope) in cases {
        let operation: Operation = serde_json::from_value(input).unwrap();
        assert!(operation.permits_delegation(&[scope.into()]));
        assert!(!operation.permits_delegation(&["execute_radarr_add".into()]));
        assert!(!operation.permits_delegation(&[]));
    }
}

#[test]
fn changed_options_do_not_bypass_duplicate_detection() {
    let first = Operation::FilmAdd {
        tmdb_id: 42,
        root_folder_id: 1,
        quality_profile_id: 2,
        monitored: true,
    };
    let second = Operation::FilmAdd {
        tmdb_id: 42,
        root_folder_id: 3,
        quality_profile_id: 4,
        monitored: false,
    };
    assert_ne!(first, second);
    assert!(first.conflicts_with(&second));
}

#[test]
fn exact_film_intent_rejects_claimed_approval() {
    let mut input = json!({
        "operation": "film_add",
        "tmdb_id": 42,
        "root_folder_id": 1,
        "quality_profile_id": 2,
        "monitored": true
    });
    let operation: Operation = serde_json::from_value(input.clone()).unwrap();
    assert!(operation.valid());
    input["userApproved"] = json!(true);
    assert!(serde_json::from_value::<Operation>(input).is_err());
}

#[test]
fn seasons_must_be_explicit_unique_and_sorted() {
    let mut input = json!({
        "operation": "series_add",
        "tvdb_id": 42,
        "root_folder_id": 1,
        "quality_profile_id": 2,
        "series_type": "anime",
        "seasons": [0, 1, 2]
    });
    for (seasons, expected) in [
        (json!([0, 1, 2]), true),
        (json!([1, 1]), false),
        (json!([]), false),
        (json!([2, 1]), false),
    ] {
        input["seasons"] = seasons;
        let operation: Operation = serde_json::from_value(input.clone()).unwrap();
        assert_eq!(operation.valid(), expected);
    }
}

#[test]
fn seerr_seasons_exclude_specials() {
    let mut operation = Operation::SeriesRequest {
        tmdb_id: 42,
        account_id: 1,
        destination_id: 2,
        root_folder: "/media/series".into(),
        is_4k: false,
        seasons: vec![0, 1],
    };
    assert!(!operation.permits_delegation(&["execute_seerr_request".into()]));
    if let Operation::SeriesRequest { seasons, .. } = &mut operation {
        *seasons = vec![1, 2];
    }
    assert!(operation.permits_delegation(&["execute_seerr_request".into()]));
    assert!(!operation.permits_delegation(&["execute_sonarr_add".into()]));
}

#[test]
fn artist_identity_and_profiles_are_required() {
    let mut input = json!({
        "operation": "artist_add",
        "musicbrainz_id": "12345678-1234-1234-1234-123456789abc",
        "root_folder_id": 1,
        "quality_profile_id": 2,
        "metadata_profile_id": 3
    });
    assert!(serde_json::from_value::<Operation>(input.clone())
        .unwrap()
        .valid());
    input["musicbrainz_id"] = json!("42");
    assert!(!serde_json::from_value::<Operation>(input).unwrap().valid());
}

#[test]
fn assistant_download_controls_are_read_only() {
    for action in ["pause", "resume", "cancel"] {
        let input = json!({
            "operation": "download_control",
            "client": "download_station",
            "task_id": "a".repeat(64),
            "action": action
        });
        assert!(serde_json::from_value::<Operation>(input).is_err());
    }
}

#[test]
fn container_requires_full_identity_and_environment() {
    for (environment_id, container_id, expected) in [
        (1, "a".repeat(64), true),
        (0, "a".repeat(64), false),
        (1, "a".repeat(12), false),
        (1, "z".repeat(64), false),
    ] {
        assert_eq!(
            Operation::ContainerRestart {
                environment_id,
                container_id,
            }
            .valid(),
            expected
        );
    }
}
