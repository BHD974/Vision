use super::*;

#[test]
fn custom_movie_editions_are_preserved() {
    for edition in [
        "IMAX",
        "Assembly Cut",
        "Tartampion",
        "Édition d'été",
        "  Custom  ",
    ] {
        let path = format!("Movie {{edition-{edition}}}.mkv");
        assert_eq!(movie_edition(&path), Some(edition));
    }
    for path in [
        "Movie.mkv",
        "Movie {edition-}.mkv",
        "Movie {edition-Open.mkv",
        "Movie {edition-{bad}}.mkv",
        "Folder {edition-IMAX}/Movie.mkv",
    ] {
        assert_eq!(movie_edition(path), None);
    }
}

#[test]
fn edition_marker_is_case_insensitive_without_changing_value() {
    assert_eq!(
        movie_edition("Film {EDITION-Tartampion IMAX}.mkv"),
        Some("Tartampion IMAX")
    );
    assert_eq!(
        movie_edition("Film {Edition-Assembly Cut}.mkv"),
        Some("Assembly Cut")
    );
    assert_eq!(movie_edition("Film {edition-}.mkv"), None);
}

#[test]
fn remote_metadata_cannot_insert_markdown_images_or_html() {
    let input = "![Affiche](https://evil.test/a) <img> &lt;";
    let safe = safe_markdown_text(input);
    assert!(!safe.contains("!["));
    assert!(!safe.contains('<'));
    assert!(!safe.contains('&'));
    assert_eq!(safe_markdown_text("Dune (2021)"), "Dune (2021)");
}

#[test]
fn technical_metadata_omits_missing_fields() {
    let event: HistoryEvent = serde_json::from_value(serde_json::json!({
        "id": 1, "quality": {"quality": {"name": "Bluray-1080p"}},
        "data": {"size": "2147483648"}
    }))
    .unwrap();
    assert_eq!(
        technical_details(&event, history_size(&event)).as_deref(),
        Some("Bluray-1080p · 2.00 Gio")
    );
    let empty: HistoryEvent = serde_json::from_value(serde_json::json!({"id": 2})).unwrap();
    assert_eq!(technical_details(&empty, None), None);
    assert_eq!(
        technical_details(&empty, Some(1_073_741_824)).as_deref(),
        Some("1.00 Gio")
    );
}

#[test]
fn poster_rejects_private_and_tokenized_urls() {
    for url in [
        "http://radarr:7878/poster.jpg",
        "https://image.tmdb.org/t/p/a.jpg?apikey=secret",
        "https://image.tmdb.org.evil.test/a.jpg",
    ] {
        assert_eq!(
            poster(&[Artwork {
                cover_type: "poster".into(),
                remote_url: Some(url.into()),
            }]),
            None
        );
    }
    let url = "https://image.tmdb.org/t/p/w500/a.jpg";
    assert_eq!(
        poster(&[Artwork {
            cover_type: "poster".into(),
            remote_url: Some(url.into()),
        }])
        .as_deref(),
        Some(url)
    );
}

#[test]
fn album_metadata_checks_artist_and_formats_year() {
    let album: Album = serde_json::from_value(serde_json::json!({
        "id": 2, "artistId": 3, "title": "Thriller",
        "releaseDate": "1982-11-30T00:00:00Z",
        "artist": {"id": 3, "artistName": "Michael Jackson"}
    }))
    .unwrap();
    assert_eq!(
        album_title(&album, 2, 3).as_deref(),
        Some("Michael Jackson — Thriller (1982)")
    );
    assert_eq!(album_title(&album, 2, 4), None);
}

#[test]
fn movie_metadata_checks_identity_and_formats_year() {
    let movie = || Movie {
        id: 2,
        title: "Dune".into(),
        year: Some(2021),
        images: Vec::new(),
    };
    assert_eq!(movie_title(&movie(), 2).as_deref(), Some("Dune (2021)"));
    assert_eq!(movie_title(&movie(), 3), None);
}

#[test]
fn edition_follows_duration_in_every_language() {
    for language in ["fr", "en", "it", "de", "es"] {
        let french = "𝐓𝐢𝐭𝐫𝐞 : Film\n𝐃𝐮𝐫𝐞́𝐞 : 120 min\n𝐆𝐞𝐧𝐫𝐞 : Action";
        let mut description = if language == "fr" {
            french.to_owned()
        } else {
            localize_fields(french, language)
        };
        insert_edition(&mut description, "Tartampion IMAX", language);
        let lines: Vec<_> = description.lines().collect();
        assert_eq!(lines.len(), 4);
        assert!(lines[1].ends_with("120 min"));
        assert!(lines[2].ends_with("Tartampion IMAX"));
        assert!(lines[3].ends_with("Action"));
    }
}
