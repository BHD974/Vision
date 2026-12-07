use super::*;

pub(crate) async fn cosmic_hero() -> ([(header::HeaderName, &'static str); 2], &'static [u8]) {
    (
        [
            (header::CONTENT_TYPE, "image/webp"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        include_bytes!("../../cosmic-assets/cosmic-hero.webp"),
    )
}

pub(crate) async fn cosmic_sidebar() -> ([(header::HeaderName, &'static str); 2], &'static [u8]) {
    (
        [
            (header::CONTENT_TYPE, "image/webp"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        include_bytes!("../../cosmic-assets/cosmic-sidebar.webp"),
    )
}

pub(crate) async fn cosmic_footer() -> ([(header::HeaderName, &'static str); 2], &'static [u8]) {
    (
        [
            (header::CONTENT_TYPE, "image/webp"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        include_bytes!("../../cosmic-assets/cosmic-footer.webp"),
    )
}

/// Public, immutable WebP for the authentication screen.
pub(crate) async fn cosmic_login_background(
) -> ([(header::HeaderName, &'static str); 2], &'static [u8]) {
    (
        [
            (header::CONTENT_TYPE, "image/webp"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        include_bytes!("../../cosmic-assets/login-background.webp"),
    )
}
