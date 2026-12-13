//! Read-only, origin-bound proposal tracking for assistant clients.
use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct StatusArgs {
    proposal_id: String,
}

pub(super) fn parse(value: Value) -> Option<StatusArgs> {
    let args: StatusArgs = serde_json::from_value(value).ok()?;
    if args.proposal_id.len() != 32
        || !args
            .proposal_id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return None;
    }
    Some(args)
}

pub(super) async fn read(c: Shared, origin: GrantedOrigin, args: Value) -> Value {
    let Some(args) = parse(args) else {
        return json!({"availability":"invalid_arguments","proposalFound":false,"executionAllowed":false});
    };
    match approvals::status_for_origin(&c, &origin.0, &args.proposal_id).await {
        Ok(data) => data,
        Err(_) => json!({"availability":"unavailable","proposalFound":false,
            "executionAllowed":false}),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListArgs {
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_limit")]
    limit: usize,
    #[serde(default)]
    status: Option<proposal::ProposalStatus>,
    #[serde(default)]
    kind: Option<proposal::ProposalKind>,
}

fn default_limit() -> usize {
    20
}

fn list_args(value: Value) -> Option<ListArgs> {
    let args: ListArgs = serde_json::from_value(value).ok()?;
    (args.offset <= 2000 && (1..=20).contains(&args.limit)).then_some(args)
}

/// Paginated, origin-scoped observation only; neither approval nor execution.
pub(super) async fn list(c: Shared, origin: GrantedOrigin, args: Value) -> Value {
    let Some(args) = list_args(args) else {
        return json!({"availability":"invalid_arguments","proposals":[],
            "executionAllowed":false});
    };
    match approvals::list_for_origin(
        &c,
        &origin.0,
        args.offset,
        args.limit,
        args.status,
        args.kind,
    )
    .await
    {
        Ok(data) => data,
        Err(_) => json!({"availability":"unavailable","proposals":[],
            "executionAllowed":false}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_list_rejects_unexpected_or_unsafe_arguments() {
        let defaults = list_args(json!({})).unwrap();
        assert_eq!(defaults.offset, 0);
        assert_eq!(defaults.limit, 20);
        let explicit = list_args(json!({"offset":2,"limit":5})).unwrap();
        assert_eq!(explicit.offset, 2);
        assert_eq!(explicit.limit, 5);
        let filtered = list_args(json!({"status":"pending","kind":"seerr_request"})).unwrap();
        assert_eq!(filtered.status, Some(proposal::ProposalStatus::Pending));
        assert_eq!(filtered.kind, Some(proposal::ProposalKind::SeerrRequest));
        for bad in [
            json!({"offset":2001}),
            json!({"limit":0}),
            json!({"limit":21}),
            json!({"offset":-1}),
            json!({"execute":true}),
            json!({"origin":"another-key"}),
            json!({"proposalId":"abc"}),
            json!({"status":"executed"}),
            json!({"kind":"tdarr_restart"}),
        ] {
            assert!(list_args(bad).is_none());
        }
    }

    #[test]
    fn accepts_only_server_generated_proposal_ids() {
        assert!(parse(json!({"proposalId":"0123456789abcdef0123456789abcdef"})).is_some());
        for value in [
            json!({}),
            json!({"proposalId":"123"}),
            json!({"proposalId":"0123456789ABCDEF0123456789ABCDEF"}),
            json!({"proposalId":"0123456789abcdef0123456789abcdeg"}),
            json!({"proposalId":"0123456789abcdef0123456789abcdef","execute":true}),
        ] {
            assert!(parse(value).is_none());
        }
    }
}
