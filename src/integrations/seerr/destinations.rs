use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DestinationQuery {
    media_type: String,
    #[serde(default)]
    is4k: bool,
}

const DESTINATION_ERRORS: ReadErrors = ReadErrors {
    transport: "Destinations Seerr inaccessibles",
    status: "Lecture des destinations Seerr refusée",
    json: "Destinations Seerr invalides",
};

fn servers_path(media_type: &str) -> Result<&'static str, ApiError> {
    match media_type {
        "movie" => Ok("/api/v1/service/radarr"),
        "tv" => Ok("/api/v1/service/sonarr"),
        _ => Err(error(
            StatusCode::BAD_REQUEST,
            "Type de média Seerr invalide",
        )),
    }
}

fn profile(server: &Value, details: &Value, field: &str) -> Value {
    let list_id = server.get(field).filter(|v| !v.is_null());
    let detail_id = details["server"].get(field).filter(|v| !v.is_null());
    if list_id.is_some() && detail_id.is_some() && list_id != detail_id {
        return json!({"status":"conflict"});
    }
    let Some(id) = detail_id.or(list_id).and_then(Value::as_u64) else {
        return json!({"status":"unavailable"});
    };
    let Some(profiles) = details["profiles"].as_array() else {
        return json!({"status":"unverifiedDefault","id":id,"name":null,"profilePresent":null});
    };
    let mut matching = profiles.iter().filter(|row| row["id"] == id);
    let Some(matched) = matching.next() else {
        return json!({"status":"unverifiedDefault","id":id,"name":null,"profilePresent":false});
    };
    let name = matched["name"].as_str();
    if matching.next().is_some() {
        return json!({"status":"conflict"});
    }
    let label = name.filter(|s| {
        !s.trim().is_empty()
            && s.len() <= 100
            && s.chars()
                .all(|c| c.is_alphanumeric() || " ._()-+".contains(c))
    });
    json!({"status":"configuredDefault","id":id,"name":label,"profilePresent":true})
}

fn project_server(server: &Value, details: &Value, is4k: bool) -> Vec<Value> {
    if server.get("is4k").and_then(Value::as_bool) != Some(is4k)
        || details["server"]
            .get("is4k")
            .is_some_and(|value| !value.is_null() && value.as_bool() != Some(is4k))
    {
        return Vec::new();
    }
    let Some(server_id) = server.get("id").and_then(Value::as_u64) else {
        return Vec::new();
    };
    if details
        .get("server")
        .and_then(|v| v.get("id"))
        .and_then(Value::as_u64)
        != Some(server_id)
    {
        return Vec::new();
    }
    let Some(server_name) = server.get("name").and_then(Value::as_str) else {
        return Vec::new();
    };
    let consistent_folder = |field: &str| {
        let listed = server.get(field).and_then(Value::as_str);
        let detailed = details["server"].get(field).and_then(Value::as_str);
        if listed.is_some() && detailed.is_some() && listed != detailed {
            None
        } else {
            detailed.or(listed)
        }
    };
    let active = consistent_folder("activeDirectory");
    let anime = consistent_folder("activeAnimeDirectory");
    let is_default = server.get("isDefault").and_then(Value::as_bool) == Some(true)
        && details["server"]
            .get("isDefault")
            .is_none_or(|value| value.is_null() || value.as_bool() == Some(true));
    let Some(folders) = details.get("rootFolders").and_then(Value::as_array) else {
        return Vec::new();
    };
    let regular = profile(server, details, "activeProfileId");
    let animation = profile(server, details, "activeAnimeProfileId");
    folders
        .iter()
        .filter_map(|folder| {
            let path = folder.get("path")?.as_str()?;
            if path.is_empty() || path.len() > 2048 {
                return None;
            }
            Some(json!({
                "serverId": server_id,
                "serverName": server_name,
                "regularProfile": regular,
                "animeProfile": animation,
                "rootFolder": path,
                "isDefault": is_default && active == Some(path),
                "isAnimeDefault": is_default && anime == Some(path)
            }))
        })
        .collect()
}

/// Reads bounded destination choices for internal validation and safe Gateway projection.
pub(crate) async fn read_destinations(
    client: &ArrClient<'_>,
    media_type: &str,
    is4k: bool,
) -> Result<Vec<Value>, ApiError> {
    let path = servers_path(media_type)?;
    let servers: Vec<Value> = client.get_json(path, DESTINATION_ERRORS).await?;
    if servers.len() > 32 {
        return Err(error(StatusCode::BAD_GATEWAY, "Trop de serveurs Seerr"));
    }
    let mut destinations = Vec::new();
    for server in &servers {
        let Some(id) = server.get("id").and_then(Value::as_u64) else {
            continue;
        };
        if server.get("is4k").and_then(Value::as_bool) != Some(is4k) {
            continue;
        }
        let path = format!("{}/{}", servers_path(media_type)?, id);
        let details: Value = client.get_json(&path, DESTINATION_ERRORS).await?;
        destinations.extend(project_server(server, &details, is4k));
        if destinations.len() > 128 {
            return Err(error(StatusCode::BAD_GATEWAY, "Trop de destinations Seerr"));
        }
    }
    Ok(destinations)
}

/// Returns sanitized Seerr root folder options for the requested media type.
pub(crate) async fn list_destinations(
    State(config): State<Shared>,
    Query(params): Query<DestinationQuery>,
) -> Result<Json<Value>, ApiError> {
    let settings = config
        .seerr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Seerr non configuré"))?;
    let client = ArrClient::new(&settings, config.network_policy).await?;
    let destinations = read_destinations(&client, &params.media_type, params.is4k).await?;
    Ok(Json(json!({"destinations": destinations})))
}

fn unique_destination(destinations: &[Value], server_id: u64, folder: &str) -> bool {
    destinations
        .iter()
        .filter(|entry| entry["serverId"] == server_id && entry["rootFolder"] == folder)
        .count()
        == 1
}

pub(super) async fn verify(
    client: &ArrClient<'_>,
    media_type: &str,
    is4k: bool,
    server_id: Option<u64>,
    folder: Option<&str>,
) -> Result<(), ApiError> {
    let (Some(server_id), Some(folder)) = (server_id, folder) else {
        if server_id.is_some() || folder.is_some() {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "Destination Seerr incomplète",
            ));
        }
        return Ok(());
    };
    if folder.is_empty() || folder.len() > 2048 {
        return Err(error(StatusCode::BAD_REQUEST, "Destination Seerr invalide"));
    }
    let destinations = read_destinations(client, media_type, is4k).await?;
    if !unique_destination(&destinations, server_id, folder) {
        return Err(error(
            StatusCode::CONFLICT,
            "Destination Seerr indisponible ou modifiée",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_destination_must_be_unique() {
        let target = json!({"serverId": 0, "rootFolder": "/series"});
        let other = json!({"serverId": 1, "rootFolder": "/series"});
        assert!(unique_destination(
            &[target.clone(), other.clone()],
            0,
            "/series"
        ));
        assert!(!unique_destination(&[target.clone(), target], 0, "/series"));
        assert!(!unique_destination(&[other], 0, "/series"));
        assert!(!unique_destination(&[], 0, "/series"));
    }

    #[test]
    fn profile_joins_only_unique_consistent_defaults() {
        let server = json!({"activeProfileId":2});
        let mut data = json!({"server":{"activeProfileId":2},
            "profiles":[{"id":2,"name":"HD","apiKey":"private"}]});
        let read = |value: &Value| profile(&server, value, "activeProfileId");
        assert_eq!(read(&data)["name"], "HD");
        assert_eq!(read(&data)["profilePresent"], true);
        assert!(!read(&data).to_string().contains("private"));
        let anime = profile(&server, &data, "activeAnimeProfileId");
        assert_eq!(anime["status"], "unavailable");
        data["profiles"] = json!([{"id":3,"name":"Other"}]);
        assert_eq!(read(&data)["status"], "unverifiedDefault");
        assert_eq!(read(&data)["profilePresent"], false);
        assert_eq!(read(&data)["id"], 2);
        data["profiles"] = Value::Null;
        assert_eq!(read(&data)["status"], "unverifiedDefault");
        assert!(read(&data)["profilePresent"].is_null());
        data["profiles"] = json!([{"id":2},{"id":2}]);
        assert_eq!(read(&data)["status"], "conflict");
        data["server"]["activeProfileId"] = json!(3);
        assert_eq!(read(&data)["status"], "conflict");
    }

    #[test]
    fn root_projection_hides_server_secrets_and_checks_identity() {
        let server = json!({"id":7,"name":"Cinema","is4k":false,"isDefault":true,
            "apiKey":"private","activeDirectory":"/movies"});
        let details = json!({"server":{"id":7},
            "rootFolders":[{"path":"/movies"},{"path":"/movies/others"}]});
        let choices = project_server(&server, &details, false);
        assert_eq!(choices.len(), 2);
        let zero = json!({"id":0,"name":"First","is4k":false});
        let zero_details = json!({"server":{"id":0},"rootFolders":[{"path":"/movies"}]});
        assert_eq!(project_server(&zero, &zero_details, false).len(), 1);
        assert_eq!(choices[0]["rootFolder"], "/movies");
        assert_eq!(choices[0]["isDefault"], true);
        assert!(choices[0].get("apiKey").is_none());
        assert!(project_server(&server, &details, true).is_empty());
        let mut conflicting = details.clone();
        conflicting["server"]["is4k"] = json!(true);
        assert!(project_server(&server, &conflicting, false).is_empty());
        conflicting["server"]["is4k"] = json!(false);
        conflicting["server"]["activeDirectory"] = json!("/movies/others");
        let choices = project_server(&server, &conflicting, false);
        assert_eq!(choices.len(), 2);
        assert!(choices.iter().all(|row| row["isDefault"] == false));
        assert!(project_server(
            &server,
            &json!({"server":{"id":8},"rootFolders":[{"path":"/movies"}]}),
            false
        )
        .is_empty());
    }
}
