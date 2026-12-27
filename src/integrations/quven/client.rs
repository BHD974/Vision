use super::*;
use crate::quven::cache::{ttl_for, CacheEntry, QuvenCache};
use axum::http::header::HeaderValue;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};
use std::time::Instant;

const MAX_QUVEN_JSON_BYTES: usize = 1024 * 1024;
const MAX_QUVEN_URL_CHARS: usize = 2048;
const MAX_QUVEN_KEY_CHARS: usize = 512;

/// A network-pinned, read-only client for Quven's integration API.
pub(super) struct QuvenClient {
    http: reqwest::Client,
    base_url: String,
    key: HeaderValue,
    scope: String,
}

impl QuvenClient {
    /// Validates credentials and pins the approved private service address.
    pub(super) async fn new(
        settings: &RadarrSettings,
        policy: NetworkPolicy,
    ) -> Result<Self, ApiError> {
        if !valid_settings(settings, policy) {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "Adresse ou clé Quven invalide",
            ));
        }
        let mut key = HeaderValue::from_str(&settings.api_key)
            .map_err(|_| error(StatusCode::BAD_REQUEST, "Clé Quven invalide"))?;
        key.set_sensitive(true);
        let mut digest = Sha256::new();
        digest.update(settings.url.as_bytes());
        digest.update([0]);
        digest.update(settings.api_key.as_bytes());
        let scope = crate::security::crypto::lower_hex(&digest.finalize());
        Ok(Self {
            scope,
            http: safe_client_with_policy(&settings.url, policy).await?,
            base_url: settings.url.trim_end_matches('/').to_owned(),
            key,
        })
    }

    /// Reads and validates a response without populating the shared cache.
    pub(super) async fn read<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        let (body, _) = self.request(path, None, None).await?;
        deserialize(body)
    }

    /// Reads through a per-configuration TTL cache and performs conditional ETag requests.
    pub(super) async fn read_cached<T: DeserializeOwned>(
        &self,
        path: &str,
        cache: &QuvenCache,
    ) -> Result<T, ApiError> {
        self.read_observed(path, cache).await.map(|(data, _)| data)
    }

    /// Reports local validation age and whether a provider request was needed.
    pub(super) async fn read_observed<T: DeserializeOwned>(
        &self,
        path: &str,
        cache: &QuvenCache,
    ) -> Result<(T, Value), ApiError> {
        let key = format!("{}:{path}", self.scope);
        let generation = cache.generation().await;
        let previous = cache.lookup(&key).await;
        if let Some(entry) = previous
            .as_ref()
            .filter(|entry| Instant::now() < entry.fresh_until)
        {
            if cache.generation().await != generation {
                return Err(error(StatusCode::CONFLICT, "Configuration Quven modifiée"));
            }
            return Ok((
                deserialize(entry.body.clone())?,
                json!({
                    "source":"freshCache","providerRequests":0,
                    "checkedAgeSeconds":entry.checked_at.elapsed().as_secs(),
                    "maxAgeSeconds":entry.fresh_until.duration_since(entry.checked_at).as_secs()
                }),
            ));
        }
        cache.reserve(generation).await?;
        let (body, etag) = self
            .request(path, previous.as_ref(), Some((cache, generation)))
            .await?;
        if cache.generation().await != generation {
            return Err(error(StatusCode::CONFLICT, "Configuration Quven modifiée"));
        }
        let result = deserialize(body.clone())?;
        let ttl = ttl_for(path, &body);
        cache.store(key, body, etag, ttl, generation).await;
        if cache.generation().await != generation {
            return Err(error(StatusCode::CONFLICT, "Configuration Quven modifiée"));
        }
        Ok((
            result,
            json!({"source":"providerChecked","providerRequests":1,
                "checkedAgeSeconds":0,"maxAgeSeconds":ttl.as_secs()}),
        ))
    }

    async fn request(
        &self,
        path: &str,
        previous: Option<&CacheEntry>,
        cache: Option<(&QuvenCache, u64)>,
    ) -> Result<(serde_json::Value, Option<String>), ApiError> {
        let mut request = self
            .http
            .get(format!("{}{}", self.base_url, path))
            .header("X-Quven-Key", self.key.clone())
            .header(header::ACCEPT, "application/json");
        if let Some(etag) = previous.and_then(|entry| entry.etag.as_deref()) {
            request = request.header(header::IF_NONE_MATCH, etag);
        }
        let mut response = request
            .send()
            .await
            .map_err(|_| error(StatusCode::BAD_GATEWAY, "Quven inaccessible"))?;
        match response.status() {
            StatusCode::OK => {}
            StatusCode::NOT_MODIFIED => {
                return previous
                    .map(|entry| (entry.body.clone(), entry.etag.clone()))
                    .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Cache Quven inattendu"));
            }
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                return Err(error(
                    StatusCode::BAD_GATEWAY,
                    "Clé d'intégration Quven refusée",
                ));
            }
            StatusCode::TOO_MANY_REQUESTS => {
                if let Some((cache, generation)) = cache {
                    cache.block(generation).await;
                }
                return Err(error(
                    StatusCode::TOO_MANY_REQUESTS,
                    "Limite API Quven atteinte",
                ));
            }
            _ => {
                return Err(error(
                    StatusCode::BAD_GATEWAY,
                    match response.status().as_u16() {
                        400 => "Réponse Quven refusée (HTTP 400)",
                        404 => "Réponse Quven refusée (HTTP 404)",
                        429 => "Réponse Quven refusée (HTTP 429)",
                        500 => "Réponse Quven refusée (HTTP 500)",
                        502 => "Réponse Quven refusée (HTTP 502)",
                        503 => "Réponse Quven refusée (HTTP 503)",
                        _ => "Réponse Quven refusée",
                    },
                ));
            }
        }
        let etag = response
            .headers()
            .get(header::ETAG)
            .and_then(|value| value.to_str().ok())
            .filter(|value| value.len() <= 256)
            .map(str::to_owned);
        if response
            .content_length()
            .is_some_and(|size| size > MAX_QUVEN_JSON_BYTES as u64)
        {
            return Err(error(
                StatusCode::BAD_GATEWAY,
                "Réponse Quven trop volumineuse",
            ));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| error(StatusCode::BAD_GATEWAY, "Réponse Quven interrompue"))?
        {
            if bytes.len().saturating_add(chunk.len()) > MAX_QUVEN_JSON_BYTES {
                return Err(error(
                    StatusCode::BAD_GATEWAY,
                    "Réponse Quven trop volumineuse",
                ));
            }
            bytes.extend_from_slice(&chunk);
        }
        let data = serde_json::from_slice(&bytes)
            .map_err(|_| error(StatusCode::BAD_GATEWAY, "Données Quven invalides"))?;
        Ok((data, etag))
    }
}

fn deserialize<T: DeserializeOwned>(data: serde_json::Value) -> Result<T, ApiError> {
    serde_json::from_value(data)
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Données Quven invalides"))
}

fn valid_settings(settings: &RadarrSettings, policy: NetworkPolicy) -> bool {
    settings.url.len() <= MAX_QUVEN_URL_CHARS
        && policy.valid_url(&settings.url)
        && !settings.api_key.is_empty()
        && settings.api_key.len() <= MAX_QUVEN_KEY_CHARS
        && settings.api_key.bytes().all(|b| b.is_ascii_graphic())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quven::models::ServerInfo;
    use axum::{routing::get, Json, Router};
    use serde_json::json;

    #[test]
    fn rejects_untrusted_urls_and_malformed_keys() {
        for (url, key) in [
            ("http://127.0.0.1:5181", "secret"),
            ("http://192.168.1.10:5181/?key=secret", "qvn_secret"),
            ("http://user:pass@192.168.1.10:5181", "qvn_secret"),
            ("http://192.168.1.10:5181", "bad\nkey"),
            ("http://192.168.1.10:5181", ""),
        ] {
            let settings = RadarrSettings {
                url: url.into(),
                api_key: key.into(),
            };
            assert!(!valid_settings(&settings, NetworkPolicy::Production));
        }
        let settings = RadarrSettings {
            url: "http://192.168.1.10:5181".into(),
            api_key: "qvn_secret".into(),
        };
        assert!(valid_settings(&settings, NetworkPolicy::Production));
    }

    #[tokio::test]
    async fn read_only_client_authenticates_and_bounds_responses() {
        let app = Router::new()
            .route(
                "/api/integration/v1/server",
                get(|headers: HeaderMap| async move {
                    if headers.get("X-Quven-Key").and_then(|v| v.to_str().ok())
                        != Some("qvn_secret")
                    {
                        return (StatusCode::UNAUTHORIZED, Json(json!({})));
                    }
                    (
                        StatusCode::OK,
                        Json(json!({
                            "serverId": "test-id", "name": "Quven", "version": "1.5.16",
                            "apiVersion": 1, "startedUtc": "2026-11-27T00:00:00Z"
                        })),
                    )
                }),
            )
            .route("/invalid", get(|| async { "not json" }))
            .route("/limit", get(|| async { StatusCode::TOO_MANY_REQUESTS }))
            .route(
                "/large",
                get(|| async { vec![b' '; MAX_QUVEN_JSON_BYTES + 1] }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let settings = RadarrSettings {
            url: format!("http://{address}"),
            api_key: "qvn_secret".into(),
        };
        let client = QuvenClient::new(&settings, NetworkPolicy::LoopbackTest)
            .await
            .unwrap();
        let server: ServerInfo = client.read("/api/integration/v1/server").await.unwrap();
        assert_eq!(server.api_version, 1);
        for path in ["/invalid", "/limit", "/large"] {
            assert!(client.read::<ServerInfo>(path).await.is_err());
        }
        task.abort();
    }
    #[tokio::test]
    async fn uses_ttl_and_etag_without_reusing_another_key() {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        let calls = Arc::new(AtomicUsize::new(0));
        let server_calls = calls.clone();
        let app = Router::new().route(
            "/api/integration/v1/statistics",
            get(move |headers: HeaderMap| {
                let calls = server_calls.clone();
                async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    if headers
                        .get("X-Quven-Key")
                        .and_then(|value| value.to_str().ok())
                        != Some("qvn_secret")
                    {
                        return (
                            StatusCode::UNAUTHORIZED,
                            [(header::ETAG, "\"v1\"")],
                            String::new(),
                        );
                    }
                    if headers
                        .get(header::IF_NONE_MATCH)
                        .and_then(|value| value.to_str().ok())
                        == Some("\"v1\"")
                    {
                        return (
                            StatusCode::NOT_MODIFIED,
                            [(header::ETAG, "\"v1\"")],
                            String::new(),
                        );
                    }
                    (
                        StatusCode::OK,
                        [(header::ETAG, "\"v1\"")],
                        json!({
                            "movieCount": 12, "showCount": 2, "episodeCount": 9,
                            "fileCount": 21, "totalStorageBytes": 100
                        })
                        .to_string(),
                    )
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let settings = RadarrSettings {
            url: format!("http://{address}"),
            api_key: "qvn_secret".into(),
        };
        let client = QuvenClient::new(&settings, NetworkPolicy::LoopbackTest)
            .await
            .unwrap();
        let cache = QuvenCache::default();
        let path = "/api/integration/v1/statistics";
        let (value, proof): (Value, Value) = client.read_observed(path, &cache).await.unwrap();
        assert_eq!(value["movieCount"], 12);
        assert_eq!(proof["source"], "providerChecked");
        assert_eq!(proof["providerRequests"], 1);
        let (again, proof): (Value, Value) = client.read_observed(path, &cache).await.unwrap();
        assert_eq!(again, value);
        assert_eq!(proof["source"], "freshCache");
        assert_eq!(proof["providerRequests"], 0);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let cache_key = format!("{}:{path}", client.scope);
        cache.expire_for_test(&cache_key).await;
        let (refreshed, proof): (Value, Value) = client.read_observed(path, &cache).await.unwrap();
        assert_eq!(refreshed, value);
        assert_eq!(proof["source"], "providerChecked");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        let other = RadarrSettings {
            api_key: "different_key".into(),
            ..settings
        };
        let client_other = QuvenClient::new(&other, NetworkPolicy::LoopbackTest)
            .await
            .unwrap();
        assert!(client_other
            .read_cached::<serde_json::Value>(path, &cache)
            .await
            .is_err());
        task.abort();
    }
}
