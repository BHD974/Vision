//! Sanitized diagnostics shared by ARR preparation and confirmation.
use super::*;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum ArrFailure {
    PermissionDenied,
    IdentityMismatch,
    RejectionIneligible,
    ConsentMismatch,
    ConfirmationExpired,
    SelectionChanged,
    SearchPending,
    SearchBusy,
    ReadTimeout,
    ProviderUnavailable,
}

impl ArrFailure {
    pub(super) fn response(self) -> ApiError {
        use StatusCode as Code;
        let (status, message) = match self {
            Self::PermissionDenied => (Code::FORBIDDEN, "Permission ARR insuffisante"),
            Self::IdentityMismatch => (Code::CONFLICT, "Association ARR incohérente"),
            Self::RejectionIneligible => (Code::CONFLICT, "Dérogation ARR inadmissible"),
            Self::ConsentMismatch => (Code::CONFLICT, "Consentement ARR incompatible"),
            Self::ConfirmationExpired => (Code::CONFLICT, "Confirmation ARR expirée"),
            Self::SelectionChanged => (Code::CONFLICT, "Sélection ARR modifiée ou absente"),
            Self::SearchPending => (Code::CONFLICT, "Recherche ARR encore en cours"),
            Self::SearchBusy => (Code::SERVICE_UNAVAILABLE, "Recherche ARR occupée"),
            Self::ReadTimeout => (Code::GATEWAY_TIMEOUT, "Vérification ARR expirée"),
            Self::ProviderUnavailable => (Code::BAD_GATEWAY, "Fournisseur ARR indisponible"),
        };
        let body = json!({"error":message,"arrFailure":self,"retryAllowed":false});
        (status, Json(body))
    }
}

/// Accepts only one exact candidate from the closed read-only projection.
pub(super) fn selected(result: Value) -> Result<Value, ApiError> {
    let refusal = match (result["availability"].as_str(), result["reason"].as_str()) {
        (Some("pending"), _) => ArrFailure::SearchPending,
        (Some("unavailable"), Some("busy")) => ArrFailure::SearchBusy,
        (Some("unavailable"), Some("timeout")) => ArrFailure::ReadTimeout,
        (Some("partial"), _) => {
            let rows = result["releases"].as_array().map(Vec::as_slice);
            match (result["selectionMatched"].as_bool(), rows) {
                (Some(true), Some([row])) if row.is_object() => return Ok(row.clone()),
                _ => ArrFailure::SelectionChanged,
            }
        }
        _ => ArrFailure::ProviderUnavailable,
    };
    Err(refusal.response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfinished_candidate_search_never_issues_evidence_or_retry_permission() {
        for (state, reason, expected) in [
            ("pending", "", "searchPending"),
            ("unavailable", "busy", "searchBusy"),
            ("unavailable", "timeout", "readTimeout"),
            ("unavailable", "private", "providerUnavailable"),
            ("partial", "", "selectionChanged"),
        ] {
            let input = json!({
                "availability":state,"reason":reason,"selectionMatched":true,
                "releases":[{"title":"private"},{"title":"private"}]
            });
            let (_, Json(body)) = selected(input).unwrap_err();
            assert_eq!(body["arrFailure"], expected);
            assert_eq!(body["retryAllowed"], false);
            assert!(!body.to_string().contains("private"));
        }
    }
}
