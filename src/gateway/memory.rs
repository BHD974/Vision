//! Explicit administrator statements only. No raw chat or operational grants.
use super::*;
use crate::storage::json_file::JsonFile;
use personal_identity::PersonalIdentity;
use std::sync::atomic::Ordering;

const VERSION: u8 = 1;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Language {
    Fr,
    En,
    Es,
    It,
    De,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Genre {
    Crime,
    Documentary,
    Drama,
    Comedy,
    Horror,
    Adventure,
    Fantasy,
    ScienceFiction,
    Isekai,
    Ecchi,
    Vrmmo,
}

impl Genre {
    const ALL: [Self; 11] = [
        Self::Crime,
        Self::Documentary,
        Self::Drama,
        Self::Comedy,
        Self::Horror,
        Self::Adventure,
        Self::Fantasy,
        Self::ScienceFiction,
        Self::Isekai,
        Self::Ecchi,
        Self::Vrmmo,
    ];
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum SeasonPolicy {
    CompleteOnly,
    AllowPartial,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Entry {
    audio_language: Option<Language>,
    season_policy: Option<SeasonPolicy>,
    #[serde(default)]
    preferred_genres: Vec<Genre>,
    #[serde(default)]
    avoided_genres: Vec<Genre>,
}

impl Entry {
    fn valid(&self) -> bool {
        let mut seen = Vec::new();
        for genre in self.preferred_genres.iter().chain(&self.avoided_genres) {
            if seen.contains(genre) {
                return false;
            }
            seen.push(*genre);
        }
        !seen.is_empty() || self.audio_language.is_some() || self.season_policy.is_some()
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Statement {
    identity: PersonalIdentity,
    updated_at: u64,
    entry: Entry,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u8,
    revision: u64,
    statement: Option<Statement>,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            version: VERSION,
            revision: 0,
            statement: None,
        }
    }
}

impl Document {
    fn valid(&self) -> bool {
        self.version == VERSION
            && self.statement.as_ref().is_none_or(|statement| {
                self.revision > 0 && statement.updated_at > 0 && statement.entry.valid()
            })
    }

    fn view(&self, identity: &PersonalIdentity) -> Value {
        let selected = self.statement.as_ref().filter(|s| &s.identity == identity);
        json!({"revision":self.revision,"entry":selected.map(|s| &s.entry),
            "updatedAt":selected.map(|s| s.updated_at),
            "profileChanged":self.statement.is_some() && selected.is_none(),
            "provenance":selected.map(|_| "administrator"),
            "preferenceFields":["audioLanguage","preferredGenres","avoidedGenres"],
            "supportedGenres":Genre::ALL,
            "decisionFields":["seasonPolicy"],"grantsAuthorization":false,
            "watchStatusPolicy":"providerFlagsAreNotPlaybackEventsCompletionOrPreferences"})
    }
}

fn file(c: &Shared) -> JsonFile<Document> {
    JsonFile::new(c.gateway.file.with_file_name("personal-memory.json"))
}

fn unavailable() -> ApiError {
    error(StatusCode::INTERNAL_SERVER_ERROR, "Mémoire indisponible")
}

fn invalid() -> ApiError {
    error(StatusCode::BAD_REQUEST, "Préférences invalides")
}

async fn load(c: &Shared) -> Result<Document, ApiError> {
    let doc = file(c).load_or_default().await.map_err(|_| unavailable())?;
    if !doc.valid() {
        return Err(unavailable());
    }
    Ok(doc)
}

/// Validates captured memory against the selected identity without re-reading it.
#[cfg(target_os = "linux")]
pub(crate) fn validate_recovery_memory(
    bytes: &[u8],
    identity: &PersonalIdentity,
) -> std::io::Result<()> {
    let doc: Document = crate::storage::recovery_capture::exact_document(bytes)?;
    if !doc.valid()
        || doc
            .statement
            .as_ref()
            .is_some_and(|s| &s.identity != identity)
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Invalid or stale personal memory",
        ));
    }
    Ok(())
}

/// Reads the current statement under the same lock as profile changes.
async fn snapshot(c: &Shared) -> Result<Value, ApiError> {
    let _guard = c.gateway.history_lock.lock().await;
    let identity = personal_identity::load(c).await?;
    let mut result = load(c).await?.view(&identity);
    result["profileRevision"] = json!(c.gateway.history_revision.load(Ordering::SeqCst));
    Ok(result)
}

/// Provides only the current explicit statement to an authorized assistant.
pub(crate) async fn read(c: &Shared) -> Result<Value, ApiError> {
    let report = snapshot(c).await?;
    Ok(
        json!({"entry":report["entry"],"updatedAt":report["updatedAt"],
        "provenance":report["provenance"],"grantsAuthorization":false,
        "preferenceFields":report["preferenceFields"],"decisionFields":report["decisionFields"],
        "supportedGenres":report["supportedGenres"],
        "watchStatusPolicy":report["watchStatusPolicy"]}),
    )
}

/// Returns the editor state for an authenticated administrator.
pub(crate) async fn status(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    Ok(Json(snapshot(&c).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    #[serde(default, rename = "profileRevision")]
    profile_revision: u64,
    revision: u64,
    entry: Value,
}

/// Replaces one statement or erases it on explicit null, retaining only the revision.
pub(crate) async fn save(
    State(c): State<Shared>,
    Json(input): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let edit: Edit = serde_json::from_value(input).map_err(|_| invalid())?;
    let entry: Option<Entry> = serde_json::from_value(edit.entry).map_err(|_| invalid())?;
    if entry.as_ref().is_some_and(|value| !value.valid()) {
        return Err(invalid());
    }
    let _guard = c.gateway.history_lock.lock().await;
    let identity = personal_identity::load(&c).await?;
    let mut doc = load(&c).await?;
    let revision = c.gateway.history_revision.load(Ordering::SeqCst);
    if edit.revision != doc.revision || revision != edit.profile_revision {
        return Err(error(StatusCode::CONFLICT, "Mémoire modifiée"));
    }
    doc.revision = doc.revision.checked_add(1).ok_or_else(unavailable)?;
    doc.statement = entry.map(|entry| Statement {
        identity: identity.clone(),
        updated_at: crate::security::session::now(),
        entry,
    });
    file(&c).save(&doc).await.map_err(|_| unavailable())?;
    let mut result = doc.view(&identity);
    result["profileRevision"] = json!(revision);
    Ok(Json(result))
}
