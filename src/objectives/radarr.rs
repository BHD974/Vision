use super::*;
use crate::storage::json_file::JsonFile;

#[derive(Clone, Serialize, Deserialize, Default)]
pub(crate) struct QualityObjectives {
    #[serde(default)]
    pub(crate) groups: Vec<Vec<String>>,
}
pub(crate) async fn get_quality_objectives(
    State(c): State<Shared>,
) -> Result<Json<Value>, ApiError> {
    let path = c.file.with_file_name("quality-objectives.json");
    let settings: QualityObjectives =
        JsonFile::new(path).load_or_default().await.map_err(|err| {
            let message = if err.kind() == std::io::ErrorKind::InvalidData {
                "Objectifs invalides"
            } else {
                "Lecture impossible"
            };
            error(StatusCode::INTERNAL_SERVER_ERROR, message)
        })?;
    Ok(Json(json!(settings)))
}
pub(crate) async fn save_quality_objectives(
    State(c): State<Shared>,
    Json(mut input): Json<QualityObjectives>,
) -> Result<Json<Value>, ApiError> {
    validate_objective_groups(&mut input.groups)?;
    let _guard = c.quality_lock.lock().await;
    let path = c.file.with_file_name("quality-objectives.json");
    JsonFile::new(path).save(&input).await.map_err(|_| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Enregistrement impossible",
        )
    })?;
    Ok(Json(json!(input)))
}

// Per-movie overrides are separate from global settings; absent entry inherits globals.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct MovieObjective {
    #[serde(default)]
    pub(crate) additive: bool,
    #[serde(default)]
    pub(crate) groups: Vec<Vec<String>>,
}
pub(crate) type MovieObjectives = std::collections::BTreeMap<u64, MovieObjective>;
pub(crate) async fn read_movie_objectives(c: &Config) -> Result<MovieObjectives, ApiError> {
    let path = c.file.with_file_name("movie-objectives.json");
    JsonFile::<MovieObjectives>::new(path)
        .load_or_default()
        .await
        .map_err(|err| {
            let message = if err.kind() == std::io::ErrorKind::InvalidData {
                "Objectifs films invalides"
            } else {
                "Lecture impossible"
            };
            error(StatusCode::INTERNAL_SERVER_ERROR, message)
        })
}
pub(crate) async fn get_movie_objectives(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    Ok(Json(json!({"movies":read_movie_objectives(&c).await?})))
}
#[derive(Deserialize)]
pub(crate) struct MovieObjectivesInput {
    pub(crate) inherit: bool,
    #[serde(default)]
    pub(crate) additive: bool,
    #[serde(default)]
    pub(crate) groups: Vec<Vec<String>>,
}
pub(crate) async fn save_movie_objectives(
    Path(id): Path<u64>,
    State(c): State<Shared>,
    Json(mut input): Json<MovieObjectivesInput>,
) -> Result<Json<Value>, ApiError> {
    if id == 0 {
        return Err(error(StatusCode::BAD_REQUEST, "Objectifs invalides"));
    }
    validate_objective_groups(&mut input.groups)?;
    let _guard = c.quality_lock.lock().await;
    let mut movies = read_movie_objectives(&c).await?;
    if input.inherit {
        movies.remove(&id);
    } else {
        if movies.len() >= 10000 && !movies.contains_key(&id) {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "Limite des objectifs films atteinte",
            ));
        }
        movies.insert(
            id,
            MovieObjective {
                additive: input.additive,
                groups: input.groups,
            },
        );
    }
    let path = c.file.with_file_name("movie-objectives.json");
    JsonFile::new(path).save(&movies).await.map_err(|_| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Enregistrement impossible",
        )
    })?;
    Ok(Json(json!({"movies":movies})))
}
// Library profiles are keyed by Radarr root folder path.
pub(crate) type LibraryObjectives = std::collections::BTreeMap<String, MovieObjective>;
pub(crate) async fn read_library_objectives(c: &Config) -> Result<LibraryObjectives, ApiError> {
    let path = c.file.with_file_name("library-objectives.json");
    JsonFile::<LibraryObjectives>::new(path)
        .load_or_default()
        .await
        .map_err(|err| {
            let message = if err.kind() == std::io::ErrorKind::InvalidData {
                "Objectifs bibliothèques invalides"
            } else {
                "Lecture impossible"
            };
            error(StatusCode::INTERNAL_SERVER_ERROR, message)
        })
}
pub(crate) async fn get_library_objectives(
    State(c): State<Shared>,
) -> Result<Json<Value>, ApiError> {
    Ok(Json(
        json!({"libraries":read_library_objectives(&c).await?}),
    ))
}
#[derive(Deserialize)]
pub(crate) struct LibraryObjectivesInput {
    pub(crate) root: String,
    pub(crate) inherit: bool,
    #[serde(default)]
    pub(crate) additive: bool,
    #[serde(default)]
    pub(crate) groups: Vec<Vec<String>>,
}
pub(crate) async fn save_library_objectives(
    State(c): State<Shared>,
    Json(mut input): Json<LibraryObjectivesInput>,
) -> Result<Json<Value>, ApiError> {
    if input.root.trim().is_empty() || input.root.len() > 4096 {
        return Err(error(StatusCode::BAD_REQUEST, "Objectifs invalides"));
    }
    validate_objective_groups(&mut input.groups)?;
    let _guard = c.quality_lock.lock().await;
    let mut libraries = read_library_objectives(&c).await?;
    if input.inherit {
        libraries.remove(&input.root);
    } else {
        if libraries.len() >= 1000 && !libraries.contains_key(&input.root) {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "Limite des bibliothèques atteinte",
            ));
        }
        libraries.insert(
            input.root,
            MovieObjective {
                additive: input.additive,
                groups: input.groups,
            },
        );
    }
    let path = c.file.with_file_name("library-objectives.json");
    JsonFile::new(path).save(&libraries).await.map_err(|_| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Enregistrement impossible",
        )
    })?;
    Ok(Json(json!({"libraries":libraries})))
}
