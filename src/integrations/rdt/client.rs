use super::{
    models::{Coverage, RawTorrent, TorrentSummary, TransferDetail},
    RdtSettings,
};
use crate::{error, safe_client_with_policy, security::network::NetworkPolicy, ApiError};
use axum::http::{header, HeaderValue, StatusCode};
use serde::de::DeserializeOwned;

pub(super) const AUTH_STATUS: &str = "/Api/Authentication/IsLoggedIn";
pub(super) const AUTH_LOGIN: &str = "/Api/Authentication/Login";
pub(super) const TORRENTS_PATH: &str = "/Api/Torrents";
const MAX_RDT_JSON_BYTES: usize = 8 * 1024 * 1024;
const MAX_RDT_TORRENTS: usize = 20_000;
const MAX_COOKIE_LENGTH: usize = 8192;
const MAX_DETAIL_READS: usize = 5;

/// An SSRF-guarded native RDT-Client reader; no write endpoints are exposed.
pub(super) struct RdtClient {
    http: reqwest::Client,
    base: String,
    cookie: Option<HeaderValue>,
}

impl RdtClient {
    pub(super) async fn connect(
        settings: &RdtSettings,
        policy: NetworkPolicy,
    ) -> Result<Self, ApiError> {
        settings.validate(policy)?;
        let mut client = Self {
            http: safe_client_with_policy(&settings.url, policy).await?,
            base: settings.url.trim_end_matches('/').to_owned(),
            cookie: None,
        };
        let response = client
            .http
            .get(format!("{}{}", client.base, AUTH_STATUS))
            .send()
            .await
            .map_err(|_| error(StatusCode::BAD_GATEWAY, "RDT-Client inaccessible"))?;
        match response.status() {
            StatusCode::OK => {}
            StatusCode::FORBIDDEN => client.login(settings).await?,
            StatusCode::PAYMENT_REQUIRED => {
                return Err(error(
                    StatusCode::BAD_GATEWAY,
                    "RDT-Client nécessite une configuration initiale",
                ))
            }
            _ => {
                return Err(error(
                    StatusCode::BAD_GATEWAY,
                    "Authentification RDT-Client indisponible",
                ))
            }
        }
        Ok(client)
    }

    async fn login(&mut self, settings: &RdtSettings) -> Result<(), ApiError> {
        let response = self
            .http
            .post(format!("{}{}", self.base, AUTH_LOGIN))
            .json(&serde_json::json!({
                "UserName": settings.username,
                "Password": settings.password,
            }))
            .send()
            .await
            .map_err(|_| error(StatusCode::BAD_GATEWAY, "RDT-Client inaccessible"))?;
        if response.status() != StatusCode::OK {
            return Err(error(
                StatusCode::BAD_GATEWAY,
                "Identifiants RDT-Client refusés",
            ));
        }
        let cookie = response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .filter_map(|v| v.split(';').next())
            .find(|v| v.starts_with("SID=") && v.len() > 4 && v.len() <= MAX_COOKIE_LENGTH)
            .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Session RDT-Client absente"))?;
        let mut cookie = HeaderValue::from_str(cookie)
            .map_err(|_| error(StatusCode::BAD_GATEWAY, "Session RDT-Client invalide"))?;
        cookie.set_sensitive(true);
        self.cookie = Some(cookie);
        Ok(())
    }

    pub(super) async fn list(&self) -> Result<Vec<TorrentSummary>, ApiError> {
        let mut request = self.http.get(format!("{}{}", self.base, TORRENTS_PATH));
        if let Some(cookie) = self.cookie.as_ref() {
            request = request.header(header::COOKIE, cookie.clone());
        }
        let response = request
            .send()
            .await
            .map_err(|_| error(StatusCode::BAD_GATEWAY, "Lecture RDT-Client impossible"))?;
        if response.status() != StatusCode::OK {
            return Err(error(StatusCode::BAD_GATEWAY, "Lecture RDT-Client refusée"));
        }
        let raw: Vec<RawTorrent> = bounded_json(response).await?;
        if raw.len() > MAX_RDT_TORRENTS {
            return Err(error(
                StatusCode::BAD_GATEWAY,
                "Liste RDT-Client trop volumineuse",
            ));
        }
        let mut seen = std::collections::HashSet::new();
        let mut items = Vec::with_capacity(raw.len());
        for item in raw {
            let safe = item
                .safe_summary()
                .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Identifiant RDT-Client invalide"))?;
            if !seen.insert(safe.torrent_id.to_ascii_lowercase()) {
                return Err(error(StatusCode::BAD_GATEWAY, "Doublon RDT-Client détecté"));
            }
            items.push(safe);
        }
        Ok(items)
    }
    pub(super) async fn list_with_details(&self) -> Result<Vec<TorrentSummary>, ApiError> {
        let mut items = self.list().await?;
        let mut reads = tokio::task::JoinSet::new();
        for (index, item) in items.iter_mut().take(MAX_DETAIL_READS).enumerate() {
            item.local_coverage = Coverage::Unknown;
            let mut request = self.http.get(format!(
                "{}{}/Get/{}",
                self.base, TORRENTS_PATH, item.torrent_id
            ));
            if let Some(cookie) = self.cookie.as_ref() {
                request = request.header(header::COOKIE, cookie.clone());
            }
            reads.spawn(async move {
                let detail = tokio::time::timeout(std::time::Duration::from_secs(2), async {
                    let response = request.send().await.ok()?;
                    if response.status() != StatusCode::OK {
                        return None;
                    }
                    bounded_json::<TransferDetail>(response).await.ok()
                })
                .await
                .ok()
                .flatten();
                (index, detail)
            });
        }
        while let Some(result) = reads.join_next().await {
            if let Ok((index, Some(detail))) = result {
                if let Some(item) = items.get_mut(index) {
                    if detail.torrent_id == item.torrent_id {
                        item.local_transfer = detail.summarize(&item.torrent_id);
                        item.local_coverage = match item.local_transfer {
                            Some(_) => Coverage::Available,
                            None => Coverage::Partial,
                        };
                    }
                }
            }
        }
        Ok(items)
    }
}

async fn bounded_json<T: DeserializeOwned>(response: reqwest::Response) -> Result<T, ApiError> {
    let bytes = crate::http::bounded_body(
        response,
        MAX_RDT_JSON_BYTES,
        || {
            error(
                StatusCode::BAD_GATEWAY,
                "Réponse RDT-Client trop volumineuse",
            )
        },
        || error(StatusCode::BAD_GATEWAY, "Lecture RDT-Client interrompue"),
    )
    .await?;
    serde_json::from_slice(&bytes)
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Données RDT-Client invalides"))
}
