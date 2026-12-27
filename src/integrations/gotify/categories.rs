//! Independent notification category settings; legacy preferences remain intact.
use super::*;
use crate::storage::json_file::JsonFile;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Category {
    enabled: bool,
    delay_minutes: u32,
    priority: Option<u8>,
}

impl Default for Category {
    fn default() -> Self {
        Self {
            enabled: true,
            delay_minutes: 0,
            priority: None,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Categories {
    movies: Category,
    series: Category,
    anime: Category,
    music: Category,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) tdarr: Option<CodecWait>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CodecWait {
    pub(super) enabled: bool,
    pub(super) codecs: Vec<String>,
    pub(super) hours: Option<u64>,
    pub(super) expiry: Expiry,
    #[serde(default)]
    pub(super) group_season: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) enum Expiry {
    Send,
    Warn,
    Wait,
}

impl CodecWait {
    fn valid(&self) -> bool {
        let known = ["AV1", "H265", "H264", "VP9", "MPEG-2", "VC-1"];
        matches!(self.hours, None | Some(1 | 6 | 12 | 24 | 48 | 72))
            && (!self.enabled || !self.codecs.is_empty())
            && self.codecs.len() <= known.len()
            && self.codecs.iter().enumerate().all(|(i, codec)| {
                known.contains(&codec.as_str()) && !self.codecs[..i].contains(codec)
            })
    }
}

impl Categories {
    fn category(&self, kind: &str) -> Option<&Category> {
        let category = if kind.starts_with("anime_") {
            &self.anime
        } else if kind.starts_with("episode") {
            &self.series
        } else if kind.starts_with("music") {
            &self.music
        } else if kind.starts_with("movie") {
            &self.movies
        } else {
            return None;
        };
        Some(category)
    }

    pub(super) fn enabled(&self, kind: &str) -> bool {
        self.category(kind).is_none_or(|item| item.enabled)
    }

    pub(super) fn priority(&self, kind: &str, fallback: u8) -> u8 {
        self.category(kind)
            .and_then(|item| item.priority)
            .unwrap_or(fallback)
    }

    pub(super) fn delay(&self, kind: &str) -> u32 {
        self.category(kind).map_or(0, |item| item.delay_minutes)
    }

    pub(super) fn ready(&self, kind: &str, timestamp: u64, now: u64) -> bool {
        let delay = self.delay(kind);
        delay == 0 || now >= timestamp.saturating_add(u64::from(delay) * 60)
    }

    fn valid(&self) -> bool {
        if self.tdarr.as_ref().is_some_and(|v| !v.valid()) {
            return false;
        }
        [&self.movies, &self.series, &self.anime, &self.music]
            .into_iter()
            .all(|item| item.delay_minutes <= 1440 && item.priority.is_none_or(|p| p <= 10))
    }
}

pub(super) fn file(c: &Shared) -> JsonFile<Categories> {
    JsonFile::new(c.gotify_file.with_file_name("notification-categories.json"))
}

pub(crate) async fn category_status(State(c): State<Shared>) -> Result<Json<Categories>, ApiError> {
    let _guard = c.notification_preferences_lock.lock().await;
    file(&c)
        .load_or_default()
        .await
        .map(Json)
        .map_err(|_| preferences::storage_error())
}

pub(crate) async fn save_categories(
    State(c): State<Shared>,
    Json(mut categories): Json<Categories>,
) -> Result<Json<Value>, ApiError> {
    if !categories.valid() {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Invalid notification category settings",
        ));
    }
    let _guard = c.notification_preferences_lock.lock().await;
    if categories.tdarr.is_none() {
        categories.tdarr = file(&c)
            .load_or_default()
            .await
            .map_err(|_| preferences::storage_error())?
            .tdarr;
    } else if categories.tdarr.as_ref().is_some_and(|v| v.enabled) && c.tdarr.read().await.is_none()
    {
        return Err(error(StatusCode::CONFLICT, "Tdarr unavailable"));
    }
    file(&c)
        .save(&categories)
        .await
        .map_err(|_| preferences::storage_error())?;
    Ok(Json(json!({"saved":true})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_defaults_preserve_immediate_delivery_and_global_priority() {
        let categories = Categories::default();
        assert_eq!(categories.movies.delay_minutes, 0);
        assert_eq!(categories.anime.priority, None);
        assert!(categories.valid());
        assert!(categories.enabled("movie"));
    }

    #[test]
    fn codec_wait_is_opt_in_and_validated() {
        let valid = |codecs: Value, hours: u64| {
            let input = json!({"tdarr":{"enabled":true,"codecs":codecs,
                "hours":hours,"expiry":"warn"}});
            serde_json::from_value::<Categories>(input).is_ok_and(|v| v.valid())
        };
        assert!(Categories::default().tdarr.is_none());
        assert!(valid(json!(["AV1", "H265"]), 6));
        assert!(!valid(json!(["AV1", "AV1"]), 6));
        assert!(!valid(json!(["AV1"]), 2));
        assert!(!valid(json!([]), 1));
        assert!(!valid(json!(["unknown"]), 1));
    }

    #[test]
    fn category_limits_are_independent() {
        let mut categories: Categories = serde_json::from_value(json!({
            "movies":{"delayMinutes":60},"series":{"delayMinutes":30},
            "anime":{"delayMinutes":10},"music":{"priority":3}
        }))
        .unwrap();
        assert!(categories.valid());
        assert_eq!(categories.priority("music_upgrade", 5), 3);
        assert_eq!(categories.priority("anime_episode", 5), 5);
        assert!(!categories.ready("anime_episode", 100, 699));
        assert!(categories.ready("anime_episode", 100, 700));
        assert!(!categories.ready("movie", 100, 700));
        assert!(categories.ready("music_upgrade", 100, 100));
        categories.anime.delay_minutes = 1441;
        assert!(!categories.valid());
    }
}
