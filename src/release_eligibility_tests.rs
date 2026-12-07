use super::*;

#[test]
fn sonarr_episode_association_rejects_malformed_and_conflicting_fields() {
    assert!(!sonarr_release_matches_episode(
        &json!({
        "seriesId":"invalid","episodeId":20}),
        10,
        20,
        true
    ));
    assert!(!sonarr_release_matches_episode(
        &json!({
        "seriesId":10,"episodeId":"20","episodeIds":[20]}),
        10,
        20,
        true
    ));
    assert!(!sonarr_release_matches_episode(
        &json!({
        "seriesId":10,"episodeIds":[20,"wrong"]}),
        10,
        20,
        true
    ));
    assert!(!sonarr_release_matches_episode(
        &json!({
        "seriesId":10,"episodeId":20,"episodeIds":"20"}),
        10,
        20,
        true
    ));
    assert!(!sonarr_release_matches_episode(
        &json!({
        "seriesId":10,"episodeId":20,"episodeIds":null}),
        10,
        20,
        true
    ));
    assert!(!sonarr_release_matches_episode(
        &json!({
        "seriesId":10,"episodeId":21,"episodeIds":[20]}),
        10,
        20,
        true
    ));
    assert!(sonarr_release_matches_episode(
        &json!({
        "seriesId":10,"episodeIds":[20,21]}),
        10,
        20,
        true
    ));
}

#[test]
fn sonarr_grab_eligibility_handles_specials_ambiguity_and_zero_seeders() {
    let associated = json!({"guid":"g1","indexerId":7,"seriesId":10,"episodeIds":[20],
        "protocol":"torrent","seeders":5});
    let catalog = json!([associated.clone()]);
    assert!(sonarr_grab_allowed(&catalog, &associated, 10, 20, true));
    assert!(!sonarr_grab_allowed(&catalog, &associated, 10, 21, true));
    let unassociated = json!({"guid":"g2","indexerId":7,"protocol":"torrent","seeders":3});
    assert!(!sonarr_grab_allowed(
        &json!([unassociated.clone()]),
        &unassociated,
        10,
        20,
        true
    ));
    assert!(sonarr_grab_allowed(
        &json!([unassociated.clone()]),
        &unassociated,
        10,
        20,
        false
    ));
    assert!(!sonarr_grab_allowed(
        &json!([associated.clone(), associated.clone()]),
        &associated,
        10,
        20,
        true
    ));
    let zero = json!({"guid":"g3","indexerId":7,"episodeId":20,"protocol":"torrent","seeders":0});
    assert!(!sonarr_grab_allowed(
        &json!([zero.clone()]),
        &zero,
        10,
        20,
        true
    ));
}

#[test]
fn radarr_prowlarr_counterpart_rejects_duplicate_grab_identity() {
    let candidate = json!({"title":"Movie.1080p","indexer":"Example"});
    let first = json!({"title":"Movie.1080p","indexer":"Example",
        "movieId":42,"guid":"shared","indexerId":7,"protocol":"torrent","seeders":4});
    let second = json!({"title":"Another.Movie","indexer":"Example",
        "movieId":99,"guid":"shared","indexerId":7,"protocol":"torrent","seeders":4});
    assert!(matching_radarr_counterpart(&json!([first.clone()]), &candidate, 42).is_some());
    assert!(matching_radarr_counterpart(&json!([first, second]), &candidate, 42).is_none());
}

#[test]
fn prowlarr_verification_rejects_conflicting_grab_identity() {
    let expected = json!({"guid":"g1","indexerId":7,"title":"Movie.1080p","size":123});
    let conflicting = json!({"guid":"g1","indexerId":7,"title":"Different.Movie","size":456});
    assert!(
        matching_prowlarr_release(&json!([expected.clone()]), "g1", 7, "Movie.1080p", 123)
            .is_some()
    );
    assert!(matching_prowlarr_release(
        &json!([expected, conflicting]),
        "g1",
        7,
        "Movie.1080p",
        123
    )
    .is_none());
}

#[test]
fn whitespace_only_guids_are_never_grabbable() {
    let radarr = json!({"movieId":42,"guid":"   ","indexerId":7});
    assert!(!radarr_grab_allowed(
        &grab_identity_counts(std::slice::from_ref(&radarr)),
        &radarr,
        42
    ));
    let sonarr = json!({"seriesId":4,"episodeId":9,"guid":"   ","indexerId":7});
    assert!(!sonarr_grab_allowed(
        &json!([sonarr.clone()]),
        &sonarr,
        4,
        9,
        false
    ));
    assert!(matching_prowlarr_release(&json!([]), "   ", 7, "Movie", 123).is_none());
}

#[test]
fn radarr_grab_eligibility_is_consistent_with_display() {
    let good = json!({"movieId":42,"guid":"g1","indexerId":7,"protocol":"torrent","seeders":3});
    assert!(radarr_grab_allowed(
        &grab_identity_counts(std::slice::from_ref(&good)),
        &good,
        42
    ));
    assert!(!radarr_grab_allowed(
        &grab_identity_counts(&[good.clone(), good.clone()]),
        &good,
        42
    ));
    let wrong = json!({"movieId":43,"guid":"g2","indexerId":7});
    assert!(!radarr_grab_allowed(
        &grab_identity_counts(std::slice::from_ref(&wrong)),
        &wrong,
        42
    ));
    let malformed = json!({"movieId":"42","guid":"g3","indexerId":7});
    assert!(!radarr_grab_allowed(
        &grab_identity_counts(std::slice::from_ref(&malformed)),
        &malformed,
        42
    ));
    let unseeded = json!({"movieId":42,"guid":"g4","indexerId":7,"protocol":"torrent","seeders":0});
    assert!(!radarr_grab_allowed(
        &grab_identity_counts(std::slice::from_ref(&unseeded)),
        &unseeded,
        42
    ));
}

#[test]
fn radarr_release_movie_association_rejects_malformed_ids() {
    assert!(radarr_release_matches_movie(&json!({"movieId":42}), 42));
    assert!(radarr_release_matches_movie(&json!({"title":"Film"}), 42));
    assert!(!radarr_release_matches_movie(&json!({"movieId":43}), 42));
    assert!(!radarr_release_matches_movie(&json!({"movieId":"42"}), 42));
    assert!(!radarr_release_matches_movie(&json!({"movieId":null}), 42));
    let candidate = json!({"title":"Movie.1080p","indexer":"Example"});
    let malformed = json!({"title":"Movie.1080p","indexer":"Example",
        "movieId":"42","guid":"g1","indexerId":7});
    assert!(matching_radarr_counterpart(&json!([malformed]), &candidate, 42).is_none());
}

#[test]
fn radarr_grab_rejects_wrong_or_missing_movie_identity() {
    assert!(radarr_movie_identity_matches(&json!({"id":42}), 42));
    assert!(!radarr_movie_identity_matches(&json!({"id":43}), 42));
    assert!(!radarr_movie_identity_matches(&json!({"title":"Film"}), 42));
    assert!(!radarr_movie_identity_matches(&json!({"id":42}), 0));
}
