use super::*;

#[derive(Deserialize, Serialize)]
pub(crate) struct Readiness {
    ready: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawProcess {
    #[serde(rename = "heapUsedMB")]
    heap_used_mb: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawOs {
    cpu_perc: String,
    #[serde(rename = "memUsedGB")]
    mem_used_gb: String,
    #[serde(rename = "memTotalGB")]
    mem_total_gb: String,
}

#[derive(Deserialize)]
struct RawResources {
    process: RawProcess,
    os: RawOs,
}

fn nonnegative(value: &str) -> Option<f64> {
    value
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.0)
}

/// Returns task dispatch readiness without potentially sensitive reason strings.
pub(crate) async fn readiness(State(c): State<Shared>) -> Result<Json<Readiness>, ApiError> {
    let settings = c
        .tdarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Tdarr non configuré"))?;
    let client = TdarrClient::new(&settings, c.network_policy).await?;
    Ok(Json(
        client
            .client
            .get_json("/api/v2/nodes/ready", ERRORS)
            .await?,
    ))
}

/// Returns only numeric resource measurements from the server.
pub(crate) async fn resources(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let settings = c
        .tdarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Tdarr non configuré"))?;
    let client = TdarrClient::new(&settings, c.network_policy).await?;
    let response = client
        .client
        .post("/api/v2/get-res-stats")
        .send()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, ERRORS.transport))?;
    if !response.status().is_success() {
        return Err(error(StatusCode::BAD_GATEWAY, ERRORS.status));
    }
    let raw: RawResources = ArrClient::parse_json_response(response, ERRORS).await?;
    Ok(Json(serde_json::json!({
        "process": {"heapUsedMB": nonnegative(&raw.process.heap_used_mb)},
        "os": {
            "cpuPerc": nonnegative(&raw.os.cpu_perc),
            "memUsedGB": nonnegative(&raw.os.mem_used_gb),
            "memTotalGB": nonnegative(&raw.os.mem_total_gb)
        }
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_resource_measurements() {
        for value in ["NaN", "inf", "-1", "secret"] {
            assert_eq!(nonnegative(value), None);
        }
        assert_eq!(nonnegative("0"), Some(0.0));
    }
}
