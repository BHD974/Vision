# J.A.R.V.I.S. 1.5.1 — Human Approval and Action Boundary

J.A.R.V.I.S. is a planning and read-only inspection assistant. The MCP catalogue advertises no execute, grab, delete, restart or download mutation. Its `vision_propose` tool can create a persistent review request only.

Human approval is a separate, authenticated session operation. Approved proposals remain inert. The first supported execution route is a dedicated **human-session Seerr request**, never a Gateway/MCP request. It requires an unexpired approval, a typed TMDb movie/series identity, exact Seerr target matching, an active origin with the `propose` scope, and an explicit Seerr confirmation payload. Attempt status is persisted **before** dispatch, and a possibly interrupted attempt cannot be replayed blindly.

`execution_target` is restricted to `seerr_request` proposals. Other categories, including `film_add`, `quality_review`, `lidarr_artist`, `storage_review`, and `portainer_restart`, are review-only. Approval is not execution permission for those categories.

Assistant requests never contain credentials, arbitrary URLs, filesystem paths, generic HTTP methods, executable commands, or direct integration dispatch parameters. All external catalog data is untrusted until an exact canonical identifier and the local source are checked.

Next milestones: human UI confirmation tests for Seerr, a safe action-state explanation for assistants, and separate approval and idempotency contracts for each future action. Destructive or bulk operations remain out of scope.

Regression coverage: preserve a fresh approved **Seerr** typed target when the inbox is full, evict it only after expiry, and allow non-executable approved suggestions to be evicted. No Gateway/MCP execute route is introduced.

Additional negative contract checks ensure that Gateway keys without the active `propose` scope never authorize Seerr dispatch. The assistant-facing Gateway does not expose generic `execute`, `execute-seerr`, or `dispatch` routes; the human-session route is separate. Integration-level tests should continue to cover the protected human endpoint itself.

The authenticated human inbox reports `executionSupported:false` as a compatibility guarantee for assistant execution, `humanSeerrDispatchSupported:true` for the separate confirmed human route, `gatewayExecutionSupported:false` for Gateway/MCP, and `approvalDoesNotExecute:true`. A successful human decision remains distinct from actual submission; a failed submission with an attempted marker must be investigated, not automatically retried.

Completed Seerr submissions are non-replayable even if a persisted record contains a request ID but no attempt timestamp. The authorization predicate checks both fields, and a regression test round-trips the persisted proposal through JSON to guarantee the rule survives reload.

Duplicate dispatch guards treat either a persisted attempt timestamp **or** a successful Seerr request ID as evidence of prior dispatch. An inconsistent legacy record lacking its timestamp cannot silently permit a second submission of the same typed target.

Retention policy: Seerr proposals bearing a persisted request ID remain in the durable approval inbox even when an older record lacks an attempt timestamp. This prevents history eviction from weakening the cross-proposal duplicate-submission guard. Capacity pressure fails closed instead of silently removing execution evidence.

Integration regression: a valid Gateway bearer token (including `mcp` and `propose` scopes) cannot invoke the human-only Seerr execution route, and the same endpoint rejects unauthenticated callers. A syntactically complete confirmation payload is used so the denial is an authorization test, not a malformed-request test. No upstream Seerr request is made.

Before a human submits an approved Seerr request from the confirmation dialog, the web client requests the server preflight and checks approval status, unexpired lifetime, matching canonical TMDb target, and absence of an earlier execution attempt or request ID. The backend remains authoritative and repeats all dispatch checks under its approval lock. This prevents a stale confirmation dialog from encouraging duplicate submissions.

The user-facing preflight also rejects malformed or contradictory stored decisions (non-finite creation/decision/expiry times, decisions before creation or after expiry, non-positive or unsafe TMDb IDs, and unknown media types). This is a UI guard only: the session-protected backend continues to decide whether dispatch is authorized.

## Tdarr — strictly informational

Tdarr is a read-only observation and diagnostic integration for Vision/J.A.R.V.I.S. No MCP or Gateway write tool, typed action proposal, restart, pause, requeue, job dispatch, transcoding trigger or settings mutation may be added for Tdarr, even with owner confirmation. Existing read-only status, metrics and diagnostic surfaces remain available.

## Origin-scoped assistant proposal tracking

The MCP tool `vision_proposal_status` accepts only a server-generated 32-character lowercase hexadecimal `proposalId` and the existing `propose` scope. It reads a single proposal's human decision and sanitized execution state only when the authenticated Gateway key is the same origin that created the proposal, including a live revocation/scope check. Other origins receive no proposal data; the tool never decides, approves, dispatches or retries actions. This is status observation, not conversational human consent.

## Human-session Seerr preflight

The session-authenticated `GET /api/approvals/:id/preflight-seerr` reports whether a proposed Seerr request is still eligible for a **separate** human confirmation step. It checks the unexpired typed approval, the live Gateway-origin scope and revocation state, and previously persisted dispatch attempts for the same target. It returns a sanitized reason, the validated target only when ready, and `gatewayExecutionAllowed:false`. It never dispatches, creates a token, substitutes for user consent, or gives the assistant an executable endpoint. The actual POST execution endpoint repeats all checks under the approval lock.

The existing Seerr confirmation dialog now fetches the authenticated read-only preflight immediately before submission; it verifies the exact proposal ID, eligible review phase, source, canonical TMDb identifier and media type. A failed or stale preflight prevents submission. The server independently repeats the same authorization checks under its lock during POST. Gateway/MCP cannot use the preflight or dispatch route, and preflight is not user confirmation by itself.

Additional HTTP integration coverage verifies the preflight security boundary: a Gateway bearer key (even with `mcp` and `propose` scopes) receives 401, an unauthenticated same-origin request receives 401, and an unauthenticated GET without Origin receives 401 (GET is exempt from the Origin guard). A properly authenticated human session can inspect an ineligible `film_add` proposal but receives `readyForHumanConfirmation:false`, no target and no execution authorization. These checks do not contact Seerr.

## Preflight eligibility regression coverage

The human-session read-only Seerr preflight uses one server-side eligibility predicate. Regression scenarios must preserve that approved typed Seerr requests from active `propose`-scoped origins are eligible, but pending/refused/expired proposals, revoked or disabled origins, other proposal kinds, earlier attempts and same-target dispatch attempts from other proposals remain ineligible. A preflight never replaces the authenticated human dispatch endpoint, whose checks run again before attempting a request.

The approval inbox also checks server eligibility before opening the Seerr preview, rejecting mismatched canonical targets and stale or revoked proposals. The final confirmation repeats preflight and the POST remains authoritative.

UI regression checks explicitly require the human inbox to obtain a server preflight before opening the Seerr confirmation and to validate the canonical media identity. The submit handler performs a second preflight immediately before POST; both checks are advisory to the backend's final locked authorization.

## Provider-independent confirmation navigation

Every assistant (local or hosted) can ask the human to open the existing Vision dashboard at `?approval=<32-lowercase-hex-id>#approbations`, using the actual deployment base URL known to the human. The parameter is only an advisory selection hint. The assistant must not guess or receive the deployment hostname, and must not append credentials or authorization values to the link. Vision still demands its existing authenticated human session and performs all server-side eligibility checks. Only the authenticated human can make a terminal decision; approval does not execute. For Seerr, a separate explicit confirmation remains mandatory. Other kinds remain review-only. An unknown ID must never fall back to approving another proposal.
