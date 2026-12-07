use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PieStats {
    pie_stats: BTreeMap<String, Value>,
}

async fn database_entries(client: &TdarrClient<'_>) -> Result<usize, ApiError> {
    let response = client
        .client
        .post("/api/v2/get-db-statuses")
        .send()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, ERRORS.transport))?;
    if !response.status().is_success() {
        return Err(error(StatusCode::BAD_GATEWAY, ERRORS.status));
    }
    let data: BTreeMap<String, Value> = ArrClient::parse_json_response(response, ERRORS).await?;
    Ok(data.len())
}

async fn pie_entries(client: &TdarrClient<'_>) -> Result<usize, ApiError> {
    let response = client
        .client
        .post("/api/v2/stats/get-pies")
        .json(&serde_json::json!({"data": {}}))
        .send()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, ERRORS.transport))?;
    if !response.status().is_success() {
        return Err(error(StatusCode::BAD_GATEWAY, ERRORS.status));
    }
    let data: PieStats = ArrClient::parse_json_response(response, ERRORS).await?;
    Ok(data.pie_stats.len())
}

/// Checks diagnostic endpoints without forwarding undocumented fields.
pub(crate) async fn diagnostics(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let settings = c
        .tdarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Tdarr non configuré"))?;
    let client = TdarrClient::new(&settings, c.network_policy).await?;
    let (database, pies) = tokio::join!(database_entries(&client), pie_entries(&client));
    Ok(Json(serde_json::json!({
        "databaseEntries": database?,
        "pieEntries": pies.ok()
    })))
}
