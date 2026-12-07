use super::{ArrClient, HistoryEvent, Source, ERRORS};
use serde::Deserialize;
use serde_json::Value;
#[path = "arr_format.rs"]
mod arr_format;
#[path = "arr_media_info.rs"]
mod arr_media_info;

#[derive(Deserialize)]
struct Movie {
    id: u64,
    title: String,
    year: Option<u64>,
    #[serde(default)]
    images: Vec<Artwork>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Episode {
    id: u64,
    series_id: u64,
    season_number: u64,
    episode_number: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Album {
    id: u64,
    artist_id: u64,
    title: String,
    release_date: Option<String>,
    artist: Option<Artist>,
    #[serde(default)]
    images: Vec<Artwork>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Artist {
    id: u64,
    artist_name: String,
}

fn album_title(album: &Album, id: u64, artist_id: u64) -> Option<String> {
    let artist = album.artist.as_ref()?;
    if album.id != id || album.artist_id != artist_id || artist.id != artist_id {
        return None;
    }
    let title = format!("{} — {}", artist.artist_name, album.title);
    let year = album
        .release_date
        .as_deref()
        .and_then(|date| date.get(..4))
        .and_then(|year| year.parse::<u16>().ok())
        .filter(|year| *year > 0);
    Some(match year {
        Some(year) => format!("{title} ({year})"),
        None => title,
    })
}

#[derive(Deserialize)]
struct Series {
    id: u64,
    title: String,
    #[serde(default)]
    images: Vec<Artwork>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Artwork {
    cover_type: String,
    remote_url: Option<String>,
}

fn poster(images: &[Artwork]) -> Option<String> {
    images
        .iter()
        .filter(|image| matches!(image.cover_type.as_str(), "poster" | "cover"))
        .find_map(|image| {
            let url = image.remote_url.as_deref()?;
            let path = url
                .strip_prefix("https://image.tmdb.org/")
                .or_else(|| url.strip_prefix("https://artworks.thetvdb.com/"))
                .or_else(|| url.strip_prefix("https://coverartarchive.org/"))?;
            (url.len() <= 512
                && !path.is_empty()
                && path
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.')))
            .then(|| url.to_owned())
        })
}

fn movie_title(movie: &Movie, id: u64) -> Option<String> {
    if movie.id != id || movie.title.trim().is_empty() {
        return None;
    }
    Some(match movie.year.filter(|year| *year > 0) {
        Some(year) => format!("{} ({year})", movie.title),
        None => movie.title.clone(),
    })
}

async fn official_title(
    client: &ArrClient<'_>,
    source: Source,
    event: &HistoryEvent,
) -> Option<(String, Option<String>)> {
    match source {
        Source::Radarr => {
            let id = event.movie_id?;
            let raw: Value = client
                .get_json(&format!("/api/v3/movie/{id}"), ERRORS)
                .await
                .ok()?;
            let movie: Movie = serde_json::from_value(raw.clone()).ok()?;
            let title = movie_title(&movie, id)?;
            Some((arr_format::movie(&title, &raw), poster(&movie.images)))
        }
        Source::Sonarr => {
            let id = event.episode_id?;
            let series_id = event.series_id?;
            let episode: Episode = client
                .get_json(&format!("/api/v3/episode/{id}"), ERRORS)
                .await
                .ok()?;
            let raw: Value = client
                .get_json(&format!("/api/v3/series/{series_id}"), ERRORS)
                .await
                .ok()?;
            let series: Series = serde_json::from_value(raw.clone()).ok()?;
            if episode.id != id || episode.series_id != series_id || series.id != series_id {
                return None;
            }
            Some((
                arr_format::series(
                    &series.title,
                    episode.season_number,
                    episode.episode_number,
                    &raw,
                ),
                poster(&series.images),
            ))
        }
        Source::Lidarr => {
            let id = event.album_id?;
            let artist_id = event.artist_id?;
            let album: Album = client
                .get_json(&format!("/api/v1/album/{id}"), ERRORS)
                .await
                .ok()?;
            Some((album_title(&album, id, artist_id)?, poster(&album.images)))
        }
    }
}

pub(super) async fn describe(
    client: &ArrClient<'_>,
    source: Source,
    event: &HistoryEvent,
    fallback: &str,
    include_artwork: bool,
) -> String {
    let metadata = official_title(client, source, event).await;
    let mut description: String = metadata
        .as_ref()
        .map(|(title, _)| title.as_str())
        .unwrap_or(fallback)
        .chars()
        .take(1800)
        .collect();
    if matches!(source, Source::Lidarr) || metadata.is_none() {
        let size = match history_size(event) {
            Some(size) => Some(size),
            None => imported_file_size(client, source, event).await,
        };
        if let Some(details) = technical_details(event, size) {
            description.push('\n');
            description.push_str(&details);
        }
    }
    if let Some(file) = arr_media_info::imported_file(client, source, event).await {
        let fields = arr_media_info::fields(&file);
        if !fields.is_empty() {
            let position = description
                .find("\n𝐆𝐞𝐧𝐫𝐞 : ")
                .or_else(|| description.find("\n𝐒𝐚𝐢𝐬𝐨𝐧 : "))
                .or_else(|| description.find("\n𝐒𝐲𝐧𝐨𝐩𝐬𝐢𝐬 : "))
                .unwrap_or(description.len());
            description.insert_str(position, &fields);
        }
    }
    description = safe_markdown_text(&description);
    if let Some((_, Some(url))) = metadata.filter(|_| include_artwork) {
        description.push_str(&format!("\n\n![Affiche]({url})"));
    }
    description
}

// Neutralize markup in remote metadata before appending trusted artwork.
fn safe_markdown_text(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            '!' => '！',
            '[' => '［',
            ']' => '］',
            '<' => '＜',
            '>' => '＞',
            '&' => '＆',
            '`' => '｀',
            '*' => '＊',
            '_' => '＿',
            '~' => '～',
            '\\' => '＼',
            _ => ch,
        })
        .collect()
}

fn history_size(event: &HistoryEvent) -> Option<u64> {
    event
        .data
        .as_ref()
        .and_then(|data| data.get("size").or_else(|| data.get("Size")))
        .and_then(|value| value.as_u64().or_else(|| value.as_str()?.parse().ok()))
        .filter(|size| *size > 0)
}

#[derive(Deserialize)]
struct ImportedFile {
    id: u64,
    size: u64,
}

async fn imported_file_size(
    client: &ArrClient<'_>,
    source: Source,
    event: &HistoryEvent,
) -> Option<u64> {
    let id = event
        .data
        .as_ref()
        .and_then(|data| data.get("fileId").or_else(|| data.get("FileId")))
        .and_then(|value| value.as_u64().or_else(|| value.as_str()?.parse().ok()))
        .filter(|id| *id > 0)?;
    let resource = match source {
        Source::Radarr => "moviefile",
        Source::Sonarr => "episodefile",
        Source::Lidarr => return None,
    };
    let file: ImportedFile = client
        .get_json(&format!("/api/v3/{resource}/{id}"), ERRORS)
        .await
        .ok()?;
    (file.id == id && file.size > 0).then_some(file.size)
}

fn technical_details(event: &HistoryEvent, size: Option<u64>) -> Option<String> {
    let mut fields = Vec::new();
    if let Some(quality) = event
        .quality
        .as_ref()
        .and_then(|value| value.pointer("/quality/name"))
        .and_then(|value| value.as_str())
        .filter(|value| !value.trim().is_empty())
    {
        fields.push(quality.chars().take(80).collect::<String>());
    }
    if let Some(size) = size {
        fields.push(format!("{:.2} Gio", size as f64 / 1_073_741_824.0));
    }
    (!fields.is_empty()).then(|| fields.join(" · "))
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
