use super::*;

pub(super) async fn request<T: DeserializeOwned>(
    request: reqwest::RequestBuilder,
    args: &[(&str, &str)],
) -> Result<Option<T>, ApiError> {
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
    Err((
        StatusCode::BAD_GATEWAY,
        Json(json!({
            "error": format!("Download Station : {method} a échoué (code {code} : {detail})")
        })),
    ))
}
