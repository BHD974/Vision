//! Redacted display labels for ARR root folder selections.

/// Returns only a bounded final folder component, never the full root path.
pub(super) fn label(path: &str) -> Option<&str> {
    let absolute = path.starts_with(['/', '\\'])
        || (path.as_bytes().get(1) == Some(&b':')
            && path
                .as_bytes()
                .get(2)
                .is_some_and(|b| matches!(*b, b'/' | b'\\')));
    if !absolute || path.chars().any(char::is_control) {
        return None;
    }
    let leaf = path
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()?;
    (!leaf.is_empty()
        && leaf.len() <= 120
        && !matches!(leaf, "." | "..")
        && !leaf.contains([':', '?', '#', '@']))
    .then_some(leaf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_safe_final_component_is_visible() {
        assert_eq!(label("/private/movies/"), Some("movies"));
        assert_eq!(label(r"C:\private\series"), Some("series"));
        assert_eq!(label("/"), None);
        assert_eq!(label(r"C:\"), None);
        assert_eq!(label("https://example.test/secret"), None);
        assert_eq!(label("relative/path"), None);
        assert_eq!(label("/private/.."), None);
        assert_eq!(label("/private/a\nb"), None);
    }
}
