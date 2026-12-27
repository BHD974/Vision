//! Credential-bound Seerr destination references; provider paths remain internal.
use super::{auth::GrantedCredential, *};
use crate::{arr_client::ArrClient, models::RadarrSettings};

pub(crate) mod defaults;

const PREFIX: &str = "seerr-ref:";
const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Options {
    media_type: String,
    is4k: bool,
    tmdb_id: Option<u64>,
    category: Option<defaults::Category>,
}

fn invalid() -> ApiError {
    error(
        StatusCode::CONFLICT,
        "Sélection Seerr indisponible ou modifiée",
    )
}

fn reference(
    credential: &GrantedCredential,
    settings: &RadarrSettings,
    media_type: &str,
    is4k: bool,
    account_id: u64,
    server_id: u64,
    folder: &str,
) -> Result<String, ApiError> {
    let bytes = serde_json::to_vec(&(
        "seerr-destination-v1",
        &settings.url,
        &settings.api_key,
        media_type,
        is4k,
        account_id,
        server_id,
        folder,
    ))
    .map_err(|_| invalid())?;
    let mac = credential.confirmation_mac(&bytes).ok_or_else(invalid)?;
    let hex: String = mac.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!("{PREFIX}{hex}"))
}

async fn load(
    c: &Shared,
    options: &Options,
) -> Result<(RadarrSettings, Value, Vec<Value>), ApiError> {
    let settings = c
        .seerr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Seerr non configuré"))?;
    let client = ArrClient::new(&settings, c.network_policy).await?;
    let account = crate::seerr::read_account(&client).await?;
    let rows = crate::seerr::read_destinations(&client, &options.media_type, options.is4k).await?;
    let current = c.seerr.read().await;
    if current
        .as_ref()
        .is_none_or(|value| value.url != settings.url || value.api_key != settings.api_key)
    {
        return Err(invalid());
    }
    drop(current);
    Ok((settings, account, rows))
}

fn admin_bit(account: &Value) -> Value {
    const ADMIN: u64 = 2;
    json!(account["permissions"]
        .as_u64()
        .map(|mask| mask & ADMIN != 0))
}

fn project(
    credential: &GrantedCredential,
    settings: &RadarrSettings,
    options: &Options,
    account_id: u64,
    rows: &[Value],
) -> Result<Value, ApiError> {
    let mut seen = std::collections::HashSet::new();
    let mut choices = Vec::new();
    for row in rows {
        let id = row["serverId"].as_u64().ok_or_else(invalid)?;
        let folder = row["rootFolder"].as_str().ok_or_else(invalid)?;
        let token = reference(
            credential,
            settings,
            &options.media_type,
            options.is4k,
            account_id,
            id,
            folder,
        )?;
        if !seen.insert(token.clone()) {
            return Err(invalid());
        }
        choices.push(json!({"destinationId":id,"rootFolderRef":token,
            "folderLabel":arr_destination::label(folder),"isDefault":row["isDefault"] == true,
            "regularProfile":row["regularProfile"],"animeProfile":row["animeProfile"],
            "isAnimeDefault":row["isAnimeDefault"] == true}));
    }
    let availability = if choices.is_empty() {
        "noVerifiedDestination"
    } else {
        "available"
    };
    Ok(
        json!({"destinationStatus":availability,"destinationCount":choices.len(),
        "destinationSelectionVerified":false,"profileSelectionVerified":false,
        "accountId":account_id,"accountSource":"authenticatedSeerrAccount",
        "mediaType":options.media_type,"is4k":options.is4k,"destinations":choices}),
    )
}

/// Returns the discovery schema; no mutation or account enumeration.
pub(super) fn schema() -> Value {
    json!({"type":"object","additionalProperties":false,"required":["mediaType","is4k"],
        "properties":{"mediaType":{"type":"string","enum":["movie","tv"]},"is4k":{"type":"boolean"},
            "category":{"enum":["regular","anime","ambiguous"],
                "description":"Only specify regular or anime when certain. Explicit destination wins. Ask on ambiguity."},
            "tmdbId":{"type":"integer","minimum":1}}})
}

/// Reads the currently authorized account and bounded, opaque destination choices.
pub(super) async fn read(
    c: &Shared,
    credential: &GrantedCredential,
    args: Value,
) -> Result<Value, ApiError> {
    let options: Options = serde_json::from_value(args)
        .map_err(|_| error(StatusCode::BAD_REQUEST, "Options Seerr invalides"))?;
    if !matches!(options.media_type.as_str(), "movie" | "tv") {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Type de média Seerr invalide",
        ));
    }
    if options.tmdb_id == Some(0) {
        return Err(error(StatusCode::BAD_REQUEST, "Identité Seerr invalide"));
    }
    tokio::time::timeout(TIMEOUT, async {
        let (settings, account, rows) = load(c, &options).await?;
        let account_id = account["id"].as_u64().ok_or_else(invalid)?;
        let mut result = project(credential, &settings, &options, account_id, &rows)?;
        result["accountAdmin"] = admin_bit(&account);
        result["accountNameWithheld"] = json!(true);
        if let Some(id) = options.tmdb_id {
            let client = ArrClient::new(&settings, c.network_policy).await?;
            result["media"] =
                crate::seerr::read_media_options(&client, &options.media_type, id, options.is4k)
                    .await?;
            let current = c.seerr.read().await;
            if current
                .as_ref()
                .is_none_or(|value| value.url != settings.url || value.api_key != settings.api_key)
            {
                return Err(invalid());
            }
        }
        defaults::suggest(c, &settings, &options, account_id, &rows, &mut result).await?;
        Ok(result)
    })
    .await
    .map_err(|_| error(StatusCode::GATEWAY_TIMEOUT, "Lecture Seerr expirée"))?
}

fn input_options(input: &Value) -> Result<Options, ApiError> {
    Ok(Options {
        media_type: input["args"]["mediaType"]
            .as_str()
            .ok_or_else(invalid)?
            .to_owned(),
        is4k: input["args"]["is4k"].as_bool().ok_or_else(invalid)?,
        tmdb_id: None,
        category: None,
    })
}

fn resolve_folder(
    credential: &GrantedCredential,
    settings: &RadarrSettings,
    input: &Value,
    rows: &[Value],
) -> Result<String, ApiError> {
    let options = input_options(input)?;
    let account_id = input["account_id"].as_u64().ok_or_else(invalid)?;
    let server_id = input["args"]["serverId"].as_u64().ok_or_else(invalid)?;
    let token = input["args"]["rootFolder"].as_str().ok_or_else(invalid)?;
    let mut found = None;
    for row in rows.iter().filter(|row| row["serverId"] == server_id) {
        let folder = row["rootFolder"].as_str().ok_or_else(invalid)?;
        let expected = reference(
            credential,
            settings,
            &options.media_type,
            options.is4k,
            account_id,
            server_id,
            folder,
        )?;
        if token == expected && found.replace(folder.to_owned()).is_some() {
            return Err(invalid());
        }
    }
    found.ok_or_else(invalid)
}

/// Resolves opaque intent references from fresh provider choices before preparation.
pub(super) async fn resolve(
    c: &Shared,
    credential: &GrantedCredential,
    input: &mut Value,
) -> Result<(), ApiError> {
    let folder = input["args"]["rootFolder"].as_str().ok_or_else(invalid)?;
    if !folder.starts_with(PREFIX) {
        return Ok(());
    }
    let options = input_options(input)?;
    let (settings, account, rows) = load(c, &options).await?;
    let account_id = account["id"].as_u64().ok_or_else(invalid)?;
    if input["account_id"] != account_id {
        return Err(invalid());
    }
    let folder = resolve_folder(credential, &settings, input, &rows)?;
    input["args"]["rootFolder"] = json!(folder);
    Ok(())
}

/// Binds the exact immutable intent to signed server-side evidence before dispatch.
/// The existing provider write path still performs a fresh destination read.
pub(super) fn bind_evidence(
    credential: &GrantedCredential,
    settings: &RadarrSettings,
    input: &mut Value,
    folder: &str,
) -> Result<(), ApiError> {
    let supplied = input["args"]["rootFolder"].as_str().ok_or_else(invalid)?;
    if supplied.starts_with(PREFIX) {
        let options = input_options(input)?;
        let expected = reference(
            credential,
            settings,
            &options.media_type,
            options.is4k,
            input["account_id"].as_u64().ok_or_else(invalid)?,
            input["args"]["serverId"].as_u64().ok_or_else(invalid)?,
            folder,
        )?;
        if supplied != expected {
            return Err(invalid());
        }
    } else if supplied != folder {
        return Err(invalid());
    }
    input["args"]["rootFolder"] = json!(folder);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_hide_paths_and_bind_exact_choices() {
        let credential = GrantedCredential::for_test("assistant-a");
        let other = GrantedCredential::for_test("assistant-b");
        let settings = RadarrSettings {
            url: "https://example.test".into(),
            api_key: "test-key".into(),
        };
        let options = Options {
            media_type: "tv".into(),
            is4k: false,
            tmdb_id: None,
            category: None,
        };
        let row = json!({"serverId":0,"rootFolder":"/private/series","isDefault":true});
        let rows = vec![row.clone()];
        let empty = project(&credential, &settings, &options, 7, &[]).unwrap();
        assert_eq!(empty["destinationStatus"], "noVerifiedDestination");
        assert_eq!(admin_bit(&json!({"permissions":6})), true);
        assert_eq!(admin_bit(&json!({"permissions":4})), false);
        assert!(admin_bit(&json!({})).is_null());
        let result = project(&credential, &settings, &options, 7, &rows).unwrap();
        assert!(!result.to_string().contains("/private/"));
        assert!(!result.to_string().contains("test-key"));
        assert_eq!(result["destinations"][0]["folderLabel"], "series");
        assert_eq!(result["destinationCount"], 1);
        assert_eq!(result["destinationSelectionVerified"], false);
        assert_eq!(result["profileSelectionVerified"], false);
        assert_eq!(empty["destinationCount"], 0);
        assert_eq!(empty["destinationSelectionVerified"], false);
        let token = result["destinations"][0]["rootFolderRef"].clone();
        let mut input = json!({"account_id":7,"args":{"mediaType":"tv","is4k":false,
            "serverId":0,"rootFolder":token}});
        assert_eq!(
            resolve_folder(&credential, &settings, &input, &rows).unwrap(),
            "/private/series"
        );
        assert!(resolve_folder(&other, &settings, &input, &rows).is_err());
        let duplicates = vec![row.clone(), row];
        assert!(project(&credential, &settings, &options, 7, &duplicates).is_err());
        assert!(resolve_folder(&credential, &settings, &input, &duplicates).is_err());
        let mut changed = input.clone();
        changed["args"]["is4k"] = json!(true);
        assert!(resolve_folder(&credential, &settings, &changed, &rows).is_err());
        changed = input.clone();
        changed["account_id"] = json!(8);
        assert!(resolve_folder(&credential, &settings, &changed, &rows).is_err());
        assert!(bind_evidence(&credential, &settings, &mut input, "/other/series").is_err());
        bind_evidence(&credential, &settings, &mut input, "/private/series").unwrap();
        assert_eq!(input["args"]["rootFolder"], "/private/series");
    }
}
