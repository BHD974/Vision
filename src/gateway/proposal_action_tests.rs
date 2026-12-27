use super::*;

#[test]
fn typed_actions_require_canonical_targets() {
    let mut input: ProposalInput = serde_json::from_value(serde_json::json!({
        "kind":"film_add","title":"Test","justification":"Test","consequences":"Review"
    }))
    .unwrap();
    for kind in [
        ProposalKind::FilmAdd,
        ProposalKind::SeriesAdd,
        ProposalKind::SeerrRequest,
        ProposalKind::LidarrArtist,
        ProposalKind::PortainerRestart,
    ] {
        input.kind = kind;
        assert!(input.clone().normalize().is_none());
    }
}

#[test]
fn legacy_proposals_without_target_still_deserialize() {
    let input: ProposalInput = serde_json::from_value(serde_json::json!({
        "kind":"film_add","title":"Movie","justification":"Reason",
        "consequences":"Review"
    }))
    .unwrap();
    assert!(input.target.is_none());
    assert!(input.normalize().is_none());
}

#[test]
fn input_is_bounded_and_destructive_kinds_are_rejected() {
    let mut input: ProposalInput = serde_json::from_value(serde_json::json!({
        "kind":"film_add","title":"Film","justification":"Test","consequences":"Review",
        "target":{"mediaType":"movie","externalId":42,"source":"tmdb"}
    }))
    .unwrap();
    input.title = " Film ".into();
    assert_eq!(input.clone().normalize().unwrap().title, "Film");
    input.title = "Film\nInjected".into();
    assert!(input.normalize().is_none());
    assert!(serde_json::from_str::<ProposalKind>("\"delete\"").is_err());
}

#[test]
fn portainer_restart_requires_a_typed_target_but_never_executes() {
    let input: ProposalInput = serde_json::from_value(serde_json::json!({
        "kind":"portainer_restart","title":"Restart Plex","justification":"Unresponsive",
        "consequences":"Temporary interruption"
    }))
    .unwrap();
    assert!(input.clone().normalize().is_none());
    let mut typed = input;
    typed.target = Some(ProposalTarget {
        media_type: "container".into(),
        external_id: 7,
        source: "portainer".into(),
    });
    assert!(typed.clone().normalize().is_none());
    for invalid_id in [
        "a".repeat(63),
        "a".repeat(65),
        "A".repeat(64),
        "g".repeat(64),
    ] {
        typed.target.as_mut().unwrap().media_type = format!("container:{invalid_id}");
        assert!(typed.clone().normalize().is_none());
    }
    typed.target.as_mut().unwrap().media_type = format!("container:{}", "a".repeat(64));
    assert!(typed.clone().normalize().is_some());
    typed.target.as_mut().unwrap().external_id = 0;
    assert!(typed.clone().normalize().is_none());
    typed.target.as_mut().unwrap().external_id = 7;
    typed.target.as_mut().unwrap().source = "tmdb".into();
    assert!(typed.normalize().is_none());
}

#[test]
fn lidarr_artist_requires_local_id_and_never_grants_execution() {
    let mut input: ProposalInput = serde_json::from_value(serde_json::json!({
        "kind":"lidarr_artist","title":"Artist","justification":"Review",
        "consequences":"No immediate changes",
        "target":{"mediaType":"artist","externalId":42,"source":"lidarr"}
    }))
    .unwrap();
    assert!(input.clone().normalize().is_some());
    input.target.as_mut().unwrap().external_id = 0;
    assert!(input.clone().normalize().is_none());
    input.target.as_mut().unwrap().external_id = 42;
    input.target.as_mut().unwrap().source = "musicbrainz".into();
    assert!(input.normalize().is_none());
}
