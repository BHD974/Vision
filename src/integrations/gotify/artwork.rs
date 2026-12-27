//! Size illustrated notifications at delivery, after grouping and deduplication.
use std::borrow::Cow;

const TMDB: &str = "https://image.tmdb.org/t/p/";
const TVDB: &str = "https://artworks.thetvdb.com/banners/v4/";
const COVER: &str = "https://coverartarchive.org/";
const MARKER: &str = "![Affiche](";

fn preview(url: &str) -> Option<String> {
    if let Some(path) = url.strip_prefix(TMDB) {
        let (size, file) = path.split_once('/')?;
        if file.contains('/') {
            return None;
        }
        return match size {
            "w92" | "w154" | "w185" | "w342" => Some(url.into()),
            "w500" | "w780" | "original" => Some(format!("{TMDB}w342/{file}")),
            _ => None,
        };
    }
    if let Some(path) = url.strip_prefix(TVDB) {
        let parts: Vec<_> = path.split('/').collect();
        let [kind, id, "posters", file] = parts.as_slice() else {
            return None;
        };
        if !matches!(*kind, "series" | "movie") || id.parse::<u64>().is_err() {
            return None;
        }
        let stem = file.strip_suffix(".jpg")?;
        let key = stem.strip_suffix("_t").unwrap_or(stem);
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        return Some(format!("{TVDB}{kind}/{id}/posters/{key}_t.jpg"));
    }
    let path = url.strip_prefix(COVER)?;
    let parts: Vec<_> = path.split('/').collect();
    let [kind, id, file] = parts.as_slice() else {
        return None;
    };
    if !matches!(*kind, "release" | "release-group") {
        return None;
    }
    let stem = file.strip_suffix(".jpg").unwrap_or(file);
    let key = stem.split_once('-').map_or(stem, |(key, _)| key);
    if key != "front" && key != "back" && key.parse::<u64>().is_err() {
        return None;
    }
    Some(format!("{COVER}{kind}/{id}/{key}-250"))
}

/// Restricts both generated and previously queued artwork to public provider paths.
pub(super) fn safe(url: &str) -> bool {
    let path = url
        .strip_prefix("https://image.tmdb.org/")
        .or_else(|| url.strip_prefix("https://artworks.thetvdb.com/"))
        .or_else(|| url.strip_prefix(COVER));
    url.len() <= 512
        && path.is_some_and(|p| {
            p.split('/').all(|part| {
                !matches!(part, "" | "." | "..")
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            })
        })
}

/// Uses a plain Markdown image and a separate original link for simpler clients.
pub(super) fn render(message: &str) -> Cow<'_, str> {
    if !message.contains(MARKER) {
        return Cow::Borrowed(message);
    }
    let mut result = String::new();
    let mut rest = message;
    while let Some((before, after)) = rest.split_once(MARKER) {
        result.push_str(before);
        let Some((url, tail)) = after.split_once(')') else {
            result.push_str(MARKER);
            rest = after;
            break;
        };
        if safe(url) {
            match preview(url) {
                Some(small) => {
                    result.push_str(&format!("{MARKER}{small})\n\n[Affiche originale]({url})"));
                }
                None => result.push_str(&format!("[Affiche]({url})")),
            }
        }
        rest = tail;
    }
    result.push_str(rest);
    Cow::Owned(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_provider_images_and_original_links_are_separate() {
        for (base, original, small) in [
            (TMDB, "w500/a.jpg", "w342/a.jpg"),
            (TMDB, "original/b.png", "w342/b.png"),
            (TMDB, "w780/c.jpg", "w342/c.jpg"),
            (TMDB, "w342/d.jpg", "w342/d.jpg"),
            (TMDB, "w185/e.jpg", "w185/e.jpg"),
            (
                TVDB,
                "series/1/posters/abc.jpg",
                "series/1/posters/abc_t.jpg",
            ),
            (COVER, "release/demo/front", "release/demo/front-250"),
            (
                COVER,
                "release-group/demo/123.jpg",
                "release-group/demo/123-250",
            ),
        ] {
            let url = format!("{base}{original}");
            let input = format!("Demo  \n01-03  \n{MARKER}{url})");
            let payload = super::super::message_payload("Demo", &input, 5);
            let body = serde_json::to_value(payload).unwrap();
            let expected =
                format!("Demo  \n01-03  \n{MARKER}{base}{small})\n\n[Affiche originale]({url})");
            assert_eq!(body["message"], expected);
            assert_eq!(body["priority"], 5);
            let display = &body["extras"]["client::display"];
            assert_eq!(display["contentType"], "text/markdown");
        }
    }

    #[test]
    fn multiple_posters_keep_spacing_and_never_promote_private_links() {
        let first = format!("{MARKER}{TMDB}w342/a.jpg)");
        let second = format!("{MARKER}{TMDB}w185/b.jpg)");
        let input = format!("{first}  \n{second}");
        let rendered = render(&input);
        assert!(rendered.contains(&format!("  \n{second}")));
        assert_eq!(rendered.matches(MARKER).count(), 2);
        assert_eq!(rendered.matches("[Affiche originale]").count(), 2);
        assert!(!rendered.contains("[!["));
        assert!(rendered.ends_with(&format!("[Affiche originale]({TMDB}w185/b.jpg)")));
        for bad in [
            "https://private.invalid/a",
            "https://image.tmdb.org/a?token=x",
            "https://image.tmdb.org/t/p/../a.jpg",
        ] {
            assert_eq!(render(&format!("Demo{MARKER}{bad})")), "Demo");
        }
        let old = "https://artworks.thetvdb.com/banners/posters/old.jpg";
        let fallback = format!("{MARKER}{old})");
        assert_eq!(render(&fallback), format!("[Affiche]({old})"));
        assert_eq!(render("plain\ntext"), "plain\ntext");
    }
}
