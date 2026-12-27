//! Provider throttling is separate from Gateway admission. No automatic retries.
use super::*;
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant, SystemTime},
};

const DEFAULT_DELAY_SECONDS: u64 = 60;
const MAX_ORIGINS: usize = 64;

fn delay_seconds(value: Option<&str>, now: SystemTime) -> u64 {
    let Some(value) = value else {
        return DEFAULT_DELAY_SECONDS;
    };
    if let Ok(seconds) = value.parse::<u64>() {
        return seconds.max(1);
    }
    httpdate::parse_http_date(value)
        .map(|date| {
            let duration = date.duration_since(now).unwrap_or_default();
            duration
                .as_secs()
                .saturating_add(u64::from(duration.subsec_nanos() != 0))
                .max(1)
        })
        .unwrap_or(DEFAULT_DELAY_SECONDS)
}

fn rate_limited(seconds: u64, source: &str) -> ApiError {
    let mut failure = error(
        StatusCode::TOO_MANY_REQUESTS,
        "Fournisseur IA temporairement limité",
    );
    failure.1 .0["diagnostic"] = json!({
        "code":"providerRateLimited","retryAfterSeconds":seconds,
        "source":source,"retryAllowed":false
    });
    failure
}

/// Return only normalized throttling evidence, never upstream response text.
pub(super) fn public_diagnostic(failure: &ApiError) -> Value {
    if failure.0 == StatusCode::TOO_MANY_REQUESTS
        && failure.1 .0["diagnostic"]["code"] == "providerRateLimited"
    {
        failure.1 .0["diagnostic"].clone()
    } else {
        json!({"code":"providerUnavailable","retryAllowed":false})
    }
}

/// Convert the upstream 429 before reading any response body.
pub(super) fn check_response(response: &reqwest::Response) -> Result<(), ApiError> {
    if response.status() == StatusCode::TOO_MANY_REQUESTS {
        let delay = delay_seconds(
            response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok()),
            SystemTime::now(),
        );
        return Err(rate_limited(delay, "upstream"));
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Cooldowns {
    // None is an unrepresentably long deadline, kept blocked for this process.
    origins: Mutex<HashMap<String, Option<Instant>>>,
}

impl Cooldowns {
    /// Share a cooldown across every model and key using the same origin.
    pub(super) fn check(&self, origin: &str) -> Result<(), ApiError> {
        let now = Instant::now();
        let mut origins = self.origins.lock().map_err(|_| unavailable())?;
        origins.retain(|_, deadline| deadline.is_none_or(|deadline| deadline > now));
        match origins.get(origin) {
            Some(Some(deadline)) => {
                let remaining = deadline.saturating_duration_since(now);
                let seconds = remaining
                    .as_secs()
                    .saturating_add(u64::from(remaining.subsec_nanos() != 0))
                    .max(1);
                Err(rate_limited(seconds, "cooldown"))
            }
            Some(None) => Err(rate_limited(u64::MAX, "cooldown")),
            None if origins.len() >= MAX_ORIGINS => Err(unavailable()),
            None => Ok(()),
        }
    }

    /// The common inference slot serializes check, call and observe.
    pub(super) fn observe(&self, origin: &str, failure: &ApiError) {
        let diagnostic = &failure.1 .0["diagnostic"];
        if diagnostic["code"] != "providerRateLimited" || diagnostic["source"] != "upstream" {
            return;
        }
        if let (Ok(mut origins), Some(seconds)) = (
            self.origins.lock(),
            diagnostic["retryAfterSeconds"].as_u64(),
        ) {
            origins.insert(
                origin.to_owned(),
                Instant::now().checked_add(Duration::from_secs(seconds)),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::post, Router};

    #[test]
    fn delay_honors_seconds_and_http_date() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(100);
        assert_eq!(delay_seconds(Some("120"), now), 120);
        let date = httpdate::fmt_http_date(now + Duration::from_secs(180));
        assert_eq!(delay_seconds(Some(&date), now), 180);
        assert_eq!(delay_seconds(Some("0"), now), 1);
        assert_eq!(delay_seconds(Some("invalid"), now), DEFAULT_DELAY_SECONDS);
        assert_eq!(delay_seconds(None, now), DEFAULT_DELAY_SECONDS);
        assert_eq!(delay_seconds(Some("18446744073709551615"), now), u64::MAX);
    }

    #[tokio::test]
    async fn actual_429_blocks_other_models_at_same_origin_but_not_independent_origin() {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = calls.clone();
        let fixture = Router::new().route(
            "/api/chat",
            post(move || {
                let observed = observed.clone();
                async move {
                    observed.fetch_add(1, Ordering::SeqCst);
                    (
                        StatusCode::TOO_MANY_REQUESTS,
                        [("retry-after", "120")],
                        "private upstream error",
                    )
                }
            }),
        );
        let (origin, upstream) = crate::router_tests::test_server(fixture).await;
        let policy = NetworkPolicy::LoopbackTest;
        let first = LocalModel::new(origin.clone(), "example:first".into(), policy).unwrap();
        let second = LocalModel::new(origin, "example:second".into(), policy).unwrap();
        let agents = AgentState::new(PathBuf::from("unused-test-config"));
        let error = agents
            .call(&first, policy, Task::Probe)
            .await
            .err()
            .unwrap();
        assert_eq!(error.0, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(error.1 .0["diagnostic"]["retryAfterSeconds"], 120);
        assert!(!error.1 .0.to_string().contains("private upstream error"));
        let blocked = agents
            .call(&second, policy, Task::Advisory(Topic::Av1Compatibility))
            .await
            .err()
            .unwrap();
        assert_eq!(blocked.1 .0["diagnostic"]["source"], "cooldown");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(agents.cooldowns.check("http://independent/").is_ok());
        upstream.abort();
    }
}
