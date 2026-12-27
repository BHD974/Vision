//! Session-only page over existing personal indexes.
use super::*;

/// The browser can select a page and UTC range, never an identity or enrichment mode.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Page {
    #[serde(default)]
    page: u64,
    after: Option<String>,
    before: Option<String>,
}

/// Returns cached observations without contacting any provider.
pub(crate) async fn page(
    State(c): State<Shared>,
    Query(input): Query<Page>,
) -> Result<Json<Value>, ApiError> {
    let args = parse(json!({
        "source":"plex","combined":true,"indexed":true,
        "page":input.page,"after":input.after,"before":input.before
    }))
    .ok_or_else(|| error(StatusCode::BAD_REQUEST, "Page invalide"))?;
    Ok(Json(read_history(c, args).await))
}
