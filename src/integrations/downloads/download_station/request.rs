use super::*;

pub(super) async fn request<T: DeserializeOwned>(
    request: reqwest::RequestBuilder,
    args: &[(&str, &str)],
) -> Result<Option<T>, ApiError> {
    exchange(request, args)
        .await
        .map_err(|failure| failure.error)
}

/// Carries the DSM code separately so clients never parse translated errors.
pub(super) struct Failure {
    /// Existing Download Station error.
    pub(super) error: ApiError,
    /// Stable classification for read-only projections.
    pub(super) kind: Kind,
}

/// Separates capability and permission failures from transport failures.
pub(super) enum Kind {
    Unsupported,
    Denied,
    Unavailable,
}

impl From<ApiError> for Failure {
    fn from(error: ApiError) -> Self {
        Self {
            error,
            kind: Kind::Unavailable,
        }
    }
}

/// Sends a bounded form request without putting credentials in URLs.
pub(super) async fn exchange<T: DeserializeOwned>(
    request: reqwest::RequestBuilder,
    args: &[(&str, &str)],
) -> Result<Option<T>, Failure> {
    let response = request
        .form(args)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Download Station inaccessible"))?;
    let result: Envelope<T> = bounded_json(response, "Réponse Download Station invalide").await?;
    if result.success {
        return Ok(result.data);
    }
    let code = result.error.map_or(0, |err| err.code);
    let method = args
        .iter()
        .find(|(key, _)| *key == "method")
        .map_or("requête", |(_, value)| *value);
    let detail = match code {
        101 => "paramètres API invalides",
        102 => "API DSM introuvable",
        103 => "méthode API introuvable pour la version choisie",
        104 => "version API non prise en charge",
        105 => "permissions DSM insuffisantes",
        106 => "session DSM expirée",
        107 => "session DSM concurrente",
        400 => "identifiants DSM incorrects",
        401 => "compte DSM désactivé",
        402 => "permission refusée",
        403 => "authentification à deux facteurs requise",
        404 => "authentification à deux facteurs échouée",
        _ => "erreur DSM non identifiée",
    };
    let error = (
        StatusCode::BAD_GATEWAY,
        Json(json!({
            "error": format!("Download Station : {method} a échoué (code {code} : {detail})")
        })),
    );
    Err(Failure {
        error,
        kind: match (method, code) {
            (_, 102..=104) => Kind::Unsupported,
            (_, 105) | ("login", 400..=404) | ("list_share", 407) => Kind::Denied,
            _ => Kind::Unavailable,
        },
    })
}

/// Selects a fixed API and its matching DSM session.
#[derive(Clone, Copy)]
pub(super) enum Service {
    Downloads,
    Capacity,
}

impl Service {
    fn name(self) -> &'static str {
        match self {
            Self::Downloads => "DownloadStation",
            Self::Capacity => "FileStation",
        }
    }
}

impl Session {
    /// Discovers the selected service before authenticating.
    pub(super) async fn open(
        config: &Shared,
        settings: &Settings,
        service: Service,
    ) -> Result<Self, Failure> {
        match service {
            Service::Downloads => validate(settings)?,
            Service::Capacity => validate_connection(settings)?,
        }
        let url = settings.url.trim();
        // Keep the shared SSRF protection, but report a DSM-specific failure.
        let client = safe_client_with_policy(url, config.network_policy)
            .await
            .map_err(|_| {
                error(
                    StatusCode::BAD_REQUEST,
                    "Adresse DSM interdite ou inaccessible",
                )
            })?;
        let base = url.trim_end_matches('/').to_owned();
        let (api, version) = match service {
            Service::Downloads => ("SYNO.DownloadStation.Task", 3),
            Service::Capacity => ("SYNO.FileStation.List", 2),
        };
        let query = format!("SYNO.API.Auth,{api}");
        let apis: std::collections::HashMap<String, ApiInfo> = exchange(
            client.post(format!("{base}{INFO}")),
            &[
                ("api", "SYNO.API.Info"),
                ("version", "1"),
                ("method", "query"),
                ("query", &query),
            ],
        )
        .await?
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Découverte API DSM absente"))?;
        let lookup = |name: &str, version| {
            endpoint(
                apis.get(name)
                    .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "API DSM absente"))?,
                version,
            )
        };
        // DSM 7 uses Auth v6 on entry.cgi; v2 may respond with method-not-found (103).
        // Select the highest supported version up to the officially documented v6.
        let auth = lookup("SYNO.API.Auth", 6)?;
        let task_api = lookup(api, version)
            .and_then(|endpoint| {
                if matches!(service, Service::Capacity) && endpoint.1 != "2" {
                    return Err(error(StatusCode::BAD_GATEWAY, "Version DSM incompatible"));
                }
                Ok(endpoint)
            })
            .map_err(|error| Failure {
                error,
                kind: Kind::Unsupported,
            })?;
        let login: Login = exchange(
            client.post(format!("{base}{}", auth.0)),
            &[
                ("api", "SYNO.API.Auth"),
                ("version", auth.1.as_str()),
                ("method", "login"),
                ("account", &settings.username),
                ("passwd", &settings.password),
                ("session", service.name()),
                ("format", "sid"),
            ],
        )
        .await?
        .filter(|login: &Login| !login.sid.is_empty())
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Session DSM absente"))?;
        Ok(Self {
            client,
            base,
            sid: login.sid,
            auth,
            task_api,
        })
    }

    /// Ends only the session opened for this read or download.
    pub(super) async fn end(self, service: Service) -> Result<(), Failure> {
        exchange::<Value>(
            self.client.post(format!("{}{}", self.base, self.auth.0)),
            &[
                ("api", "SYNO.API.Auth"),
                ("version", self.auth.1.as_str()),
                ("method", "logout"),
                ("session", service.name()),
                ("_sid", &self.sid),
            ],
        )
        .await?;
        Ok(())
    }
}
