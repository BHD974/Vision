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
    language: &str,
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
    let mut edition = None;
    if let Some(file) = arr_media_info::imported_file(client, source, event).await {
        if matches!(source, Source::Radarr) {
            edition = file["relativePath"]
                .as_str()
                .or_else(|| file["path"].as_str())
                .and_then(movie_edition)
                .map(str::to_owned);
        }
        let fields = arr_media_info::fields(&file, language);
        if !fields.is_empty() {
            let position = description
                .find("\n𝐆𝐞𝐧𝐫𝐞 : ")
                .or_else(|| description.find("\n𝐒𝐚𝐢𝐬𝐨𝐧 : "))
                .or_else(|| description.find("\n𝐒𝐲𝐧𝐨𝐩𝐬𝐢𝐬 : "))
                .unwrap_or(description.len());
            description.insert_str(position, &fields);
        }
    }
    if language != "fr" {
        description = localize_fields(&description, language);
    }
    description = safe_markdown_text(&description);
    if let Some(edition) = edition {
        insert_edition(&mut description, &edition, language);
    }
    if let Some((_, Some(url))) = metadata.filter(|_| include_artwork) {
        description.push_str(&format!("\n\n![Affiche]({url})"));
    }
    description
}

fn insert_edition(description: &mut String, edition: &str, language: &str) {
    let duration = if language == "fr" {
        "𝐃𝐮𝐫𝐞́𝐞".to_owned()
    } else {
        crate::i18n::translate(language, "notification.field.duration")
    };
    let position = description
        .find(&format!("\n{duration} : "))
        .map(|start| {
            description[start + 1..]
                .find('\n')
                .map_or(description.len(), |end| start + 1 + end)
        })
        .unwrap_or(description.len());
    let label = if language == "fr" {
        "𝐄́𝐝𝐢𝐭𝐢𝐨𝐧".to_owned()
    } else {
        crate::i18n::translate(language, "notification.movie.edition")
    };
    description.insert_str(
        position,
        &format!("\n{label} : {}", escape_edition(edition)),
    );
}

fn localize_fields(description: &str, language: &str) -> String {
    description
        .lines()
        .map(|line| {
            let heading = match line {
                "🍿 𝐅𝐢𝐥𝐦 🎞️" => Some("notification.heading.movie"),
                "🍿 𝐀𝐧𝐢𝐦𝐞 📺" => Some("notification.heading.anime"),
                "🍿 𝐒𝐞́𝐫𝐢𝐞 𝐓𝐕 📺" => Some("notification.heading.series"),
                "✓ Saison terminée et complète" => Some("notification.season.complete"),
                _ => None,
            };
            if let Some(key) = heading {
                return crate::i18n::translate(language, key);
            }
            if let Some((label, value)) = line.split_once(" : ") {
                let key = match label {
                    "𝐓𝐢𝐭𝐫𝐞" => "notification.field.title",
                    "𝐃𝐮𝐫𝐞́𝐞" => "notification.field.duration",
                    "𝐆𝐞𝐧𝐫𝐞" => "notification.field.genre",
                    "𝐂𝐨𝐥𝐥𝐞𝐜𝐭𝐢𝐨𝐧" => "notification.field.collection",
                    "𝐒𝐲𝐧𝐨𝐩𝐬𝐢𝐬" => "notification.field.synopsis",
                    "𝐒𝐚𝐢𝐬𝐨𝐧" => "notification.field.season",
                    "𝐄́𝐩𝐢𝐬𝐨𝐝𝐞" => "notification.field.episode",
                    "𝐑𝐞́𝐬𝐨𝐥𝐮𝐭𝐢𝐨𝐧" => "notification.field.resolution",
                    "𝐂𝐨𝐝𝐞𝐜" => "notification.field.codec",
                    "𝐋𝐚𝐧𝐠𝐮𝐞𝐬" => "notification.field.languages",
                    _ => return line.to_owned(),
                };
                return format!("{} : {value}", crate::i18n::translate(language, key));
            }
            line.to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn movie_edition(path: &str) -> Option<&str> {
    let filename = path.rsplit(['/', '\\']).next()?;
    let marker = "{edition-";
    let offset = filename.to_ascii_lowercase().find(marker)?;
    let rest = filename.get(offset + marker.len()..)?;
    let (value, _) = rest.split_once('}')?;
    (!value.trim().is_empty() && !value.contains('{') && !value.chars().any(char::is_control))
        .then_some(value)
}

fn escape_edition(value: &str) -> String {
    let mut escaped = String::new();
    for ch in value.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            _ => {
                if ch.is_ascii_punctuation() {
                    escaped.push('\\');
                }
                escaped.push(ch);
            }
        }
    }
    escaped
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
#[path = "arr_metadata_tests.rs"]
mod tests;
