use super::*;

/// Exercise production guards with disposable fixtures, without network calls.
pub(crate) fn diagnostic_guards() -> [bool; 3] {
    let mut intent = RequestIntent {
        media_type: "tv".into(),
        media_id: 42,
        is4k: false,
        server_id: None,
        root_folder: None,
        seasons: None,
        confirmation: None,
    };
    let full = complete_request_body(&intent, 7)["seasons"] == "all";
    let missing = require_confirmation(&intent).is_err();
    intent.confirmation = Some(Confirmation {
        account_id: 7,
        accepted: true,
    });
    let confirmation = missing
        && require_confirmation(&intent).is_ok()
        && verify_confirmation(&intent, 8).is_err();
    let unknown = verify_availability(&intent, &json!({})).is_err()
        && verify_availability(&intent, &json!({"mediaInfo":{"status":5,"requests":[]}})).is_err()
        && verify_availability(&intent, &json!({"mediaInfo":{"status":1}})).is_err();
    [full, confirmation, unknown]
}
