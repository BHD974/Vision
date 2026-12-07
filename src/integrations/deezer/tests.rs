use super::*;
#[test]
fn exact_album_match_accepts_shared_covers_and_rejects_conflicts() {
    let cover = "https://cdn-images.dzcdn.net/images/cover/abc/1000x1000.jpg";
    let album = json!({"data":[{"id":1,"title":"Thriller",
        "artist":{"name":"Michael Jackson"},"cover_xl":cover}]});
    assert_eq!(
        album_artwork_match(&album, "Michael Jackson", "Thriller"),
        Some(cover.to_owned())
    );
    assert!(album_artwork_match(&album, "Other Artist", "Thriller").is_none());
    assert!(album_artwork_match(&album, "Michael Jackson", "Thriller Deluxe").is_none());
    let ambiguous = json!({"data":[
        {"id":1,"title":"Thriller","artist":{"name":"Michael Jackson"},"cover_xl":cover},
        {"id":2,"title":"Thriller","artist":{"name":"Michael Jackson"},"cover_xl":cover}
    ]});
    assert_eq!(
        album_artwork_match(&ambiguous, "Michael Jackson", "Thriller"),
        Some(cover.to_owned())
    );
    let mut conflicting = ambiguous;
    conflicting["data"][1]["cover_xl"] =
        json!("https://cdn-images.dzcdn.net/images/cover/def/1000x1000.jpg");
    assert!(album_artwork_match(&conflicting, "Michael Jackson", "Thriller").is_none());
}
#[test]
fn artwork_is_only_public_deezer_cdn() {
    assert!(
        approved_artwork("https://cdn-images.dzcdn.net/images/artist/abc/1000x1000.jpg").is_some()
    );
    assert!(approved_artwork("https://127.0.0.1/images/artist/test").is_none());
    assert!(approved_artwork("https://cdn-images.dzcdn.net.evil.org/images/artist/a").is_none());
    assert!(
        approved_artwork("https://cdn-images.dzcdn.net/images/artist/a?token=secret").is_none()
    );
}
#[test]
fn album_and_track_ids_never_become_mbids() {
    assert!(approved_artwork(
        "https://cdn-images.dzcdn.net/images/artist/00000000000000000000000000000000/1000x1000.jpg"
    )
    .is_none());
    let album = json!({"data":[{"id":96126,"title":"Thriller",
        "artist":{"id":259,"name":"Michael Jackson"},
        "cover_xl":"https://cdn-images.dzcdn.net/images/cover/abc/1000x1000.jpg"}]});
    let projected = project(&album, SearchKind::Album).unwrap();
    assert_eq!(projected[0]["artistName"], "Michael Jackson");
    assert_eq!(projected[0]["matchedTitle"], "Thriller");
    assert!(projected[0]["foreignArtistId"].is_null());
    assert_eq!(projected[0]["deezerId"], 259);
    assert!(project(&json!({"error":{"code":800}}), SearchKind::Song).is_err());
}
#[test]
fn malformed_music_titles_are_not_projected() {
    for title in [" ".to_owned(), "bad\nname".to_owned(), "x".repeat(513)] {
        let body = json!({"data":[{"title":title,"artist":{"id":1,"name":"Artist"}}]});
        assert!(project(&body, SearchKind::Album).unwrap().is_empty());
    }
}

#[test]
fn artist_popularity_and_image_are_source_scoped() {
    let body = json!({"data":[{"id":259,"name":"Michael Jackson","nb_fan":13000000,
        "picture_xl":"https://cdn-images.dzcdn.net/images/artist/abc/1000x1000.jpg"}]});
    let found = project(&body, SearchKind::Artist).unwrap();
    assert_eq!(found[0]["fanCount"], 13000000);
    assert_eq!(found[0]["source"], "deezer");
    assert!(found[0]["imageUrl"].is_string());
}

#[test]
fn album_artwork_reports_safe_match_reasons_without_guessing() {
    let cover = "https://cdn-images.dzcdn.net/images/cover/abc/1000x1000.jpg";
    let exact = json!({"data":[{"id":1,"title":"Thriller",
        "artist":{"name":"Michael Jackson"},"cover_xl":cover}]});
    assert_eq!(
        album_artwork_result(&exact, "Michael Jackson", "Thriller"),
        (Some(cover.to_owned()), ArtworkMatchReason::Matched)
    );
    assert_eq!(
        album_artwork_result(&exact, "Wrong artist", "Thriller").1,
        ArtworkMatchReason::NoExactMatch
    );
    let invalid = json!({"data":[{"id":1,"title":"Thriller",
        "artist":{"name":"Michael Jackson"},"cover_xl":"http://unsafe.test/image"}]});
    assert_eq!(
        album_artwork_result(&invalid, "Michael Jackson", "Thriller"),
        (None, ArtworkMatchReason::InvalidCover)
    );
    let conflicting = json!({"data":[
        {"id":1,"title":"Thriller","artist":{"name":"Michael Jackson"},"cover_xl":cover},
        {"id":2,"title":"Thriller","artist":{"name":"Michael Jackson"},
            "cover_xl":"https://cdn-images.dzcdn.net/images/cover/def/1000x1000.jpg"}
    ]});
    assert_eq!(
        album_artwork_result(&conflicting, "Michael Jackson", "Thriller"),
        (None, ArtworkMatchReason::ConflictingCovers)
    );
}
