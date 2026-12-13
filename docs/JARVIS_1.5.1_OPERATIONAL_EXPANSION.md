# J.A.R.V.I.S. 1.5.1 — operational expansion

Owner requirement: the assistant must be able to carry out an explicitly approved action from the conversation, not merely suggest a manual dashboard operation. Direct media deletion is forbidden even with approval. ARR-managed replacement during normal import remains permitted.

## Delivery sequence

1. Typed immutable proposals for each supported action; resolve canonical service identities and server-side parameters before review. No arbitrary HTTP, commands, file paths or generic execution.
2. Establish independent human confirmation. A Gateway bearer token, a model-generated yes, a boolean confirmation flag or a challenge visible to the model cannot prove human consent. Investigate the assistant client support for a trusted user-interaction channel. If unavailable, use a separately authenticated human confirmation surface (not a mandatory full dashboard visit). Do not advertise voice-only confirmation as implemented until verified.
3. Bind approval to exact action, parameters, origin, expiry and one-time execution. Revalidate live permissions and target; persist attempt before dispatch; report unknown outcome without blind retry. Never hand administrator credentials to the model.
4. Implement allowlisted service adapters in order: Seerr request, Radarr movie/release, Sonarr series/release, Lidarr artist/album, Portainer restart, then other existing supported Vision operations (quality/monitoring settings and manual downloads; Tdarr is read-only). Respect configured profiles and root folders; resolve ambiguous choices with the owner. ARR performs imports and upgrades, not Vision.
5. Add assistant-visible status and sanitized actual results; verify denial of direct deletion and indirect deletion parameters, replay, changed target, expired/refused approvals, revoked keys, and cross-origin access. Test with disposable targets and explicit owner authorization.

## Current boundary

Existing Seerr human-session dispatch remains unchanged. This first increment adds a typed TVDB series-add proposal, still inert. No conversational approval or new service mutation is enabled. The existing action contract remains authoritative until each adapter and confirmation path is implemented and tested. No merge, publication or deployment is authorized by this document.

## Typed Portainer proposals

A Portainer restart proposal must now carry a numeric container identifier marked as `source=portainer` and `mediaType=container`. This is a review-only identity clue, not authorization to restart: a future adapter must bind the identifier to an authenticated Portainer endpoint and revalidate the container and environment at execution time. No generic container management, media deletion, or executable MCP route is added.

## Explicit Tdarr boundary (owner decision)

Tdarr integration is **informational only** for the assistant and Gateway: read status, progress, metrics, queue health and diagnostics. Do not propose, expose or implement Tdarr mutations (restart, pause/resume, requeue, transcode start, worker/node control, configuration changes, or any other write action). Human approval does not override this rule. Keep Tdarr outside the operational adapter backlog; do not remove read-only reporting tools.

## Typed Lidarr artist proposal

A Lidarr artist proposal must use `mediaType=artist`, `source=lidarr`, and a positive **local Lidarr artist database ID**. This numeric identity is only an untrusted review clue, not a MusicBrainz UUID or permission to add an artist. An artist absent from Lidarr cannot be represented by this target; a future add-artist contract must carry a canonical MusicBrainz Artist UUID as a separate typed identifier. Before any Lidarr action is introduced, the server must resolve and verify the actual identity, quality profile and root folder, with precise authenticated approval. The proposal remains review-only; no Lidarr dispatch is enabled.

## Validation regression

The proposal action test module is registered in the Rust test suite. Both Lidarr artist review and Portainer restart review reject missing identities. A local Lidarr numeric ID is not a MusicBrainz UUID. Approving either review is not an executable authorization; execution via the assistant remains disabled pending trusted human confirmation and verified service adapters.

## Origin-scoped proposal inbox

the assistant may read `vision_proposal_list` using the existing `propose` scope. Responses contain only the current authenticated Gateway key's proposals, newest first, with optional `offset` (0..2000) and `limit` (1..20, default 20), a bounded total and `hasMore`. No API input may select another origin. Entries include only server-generated IDs, human decision, timestamps and sanitized read-only execution status. No authorization to act is returned or implied. Tdarr remains informational only.

## Assistant-facing review phases

Read-only proposal status and list responses now include `execution.reviewPhase` with `pending`, `approved_not_executed`, `refused`, `cancelled`, `expired`, `outcome_unknown` and `submitted`. A stale pending decision is shown as expired even if its persisted state was not yet rewritten. Attempt/submission records take precedence, so the assistant never mistakes an unknown upstream response for permission to retry. Human decisions still require the authenticated Vision session, and no new service dispatch is enabled.

## the assistant inbox filtering

The existing read-only `vision_proposal_list` now accepts optional `status` (pending/approved/refused/expired/cancelled) and `kind` (one of seven typed proposal categories) filters in addition to bounded pagination. Filtering is performed after Gateway-key identity checks and before paging; counts and `hasMore` reflect only that origin's matching records. Clients cannot supply another origin, arbitrary action name, or execution request. This does not constitute a human approval or enable direct execution.

## Assistant next-step hints

`vision_proposal_status` and `vision_proposal_list` now include a fixed `nextStep` string for each origin-scoped proposal. The values are `await_human_review`, `open_vision_human_confirmation`, `review_only_no_dispatch`, `inspect_submitted_request`, `investigate_unknown_outcome` or `closed`. These are informational workflow hints, not permission to execute. The only possible human confirmation path remains the Vision-authenticated Seerr UI. A revoked Gateway key is still denied by the existing origin checks; a request outcome marked unknown must not be replayed automatically.

## ARR read-only proposal preflight

For a fresh human-approved film_add (TMDb movie) or series_add (TVDb series), Vision now supports the authenticated GET `/api/approvals/:id/preflight-arr`. This is strictly a catalogue identity check against the configured Radarr/Sonarr service: it reports an existing match, absence, an ambiguous duplicate or an unverified catalogue. It never writes, adds, searches, or supplies execution authorization. Revoked keys, expired approvals, attempted dispatch and mismatched typed targets remain ineligible. Subsequent implementation must verify authoritative lookup, human choice of root folder and quality profile, and separate one-time dispatch; absence alone is not evidence that an add is safe.

## Human ARR inspection UI

In the authenticated Vision approval center, freshly approved `film_add` and `series_add` proposals display a read-only Radarr/Sonarr verification action. The button calls only `GET /api/approvals/:id/preflight-arr`, verifies the proposal ID and exact typed target returned by the server, and displays catalogue availability. No new ARR write route, profile selection, search, download or execution permission is exposed. The assistant remains unable to invoke this session-protected endpoint. A later one-time dispatch must require an additional explicit human confirmation and validated service-specific options.

## ARR read-only destination and quality options

When an approved, typed media target is absent from the local ARR catalogue, the authenticated preflight reads `/api/v3/rootfolder` and `/api/v3/qualityprofile` from the configured Radarr or Sonarr instance. Only bounded, distinct positive IDs and textual labels are returned. The human inbox displays these options for inspection, not as preselected values or executable choices. Invalid, duplicate or oversized option lists are rejected and represented as unavailable; no fallback is guessed. No profile, destination or dispatch can be selected by an assistant.

## Human-only ARR option selection (non-executing)

After a read-only preflight confirms an absent media identity and valid nonempty root-folder and quality-profile lists, the Vision human approval inbox offers two explicit dropdowns. Both begin unselected. Selection is local UI draft only: no API request, authorization token, action button, or ARR mutation is issued. The user sees the exact selected folder/profile names and a clear statement that nothing was added. Invalid, duplicate or unbounded option lists are rejected; changing or refreshing the inbox discards the selection. This is preparation for a separate, server-validated one-time execution path, which remains intentionally unimplemented.

## ARR server-side choice revalidation (still read-only)

Vision now offers a human-session-only POST `/api/approvals/:id/validate-arr-draft` containing exactly `rootFolderId` and `qualityProfileId`. The server refuses unknown fields, resolves a fresh approved typed proposal and its still-active originating key, rechecks the full ARR catalogue for duplicates, and freshly retrieves root folders and quality profiles from the configured service. Both IDs must match a unique verified option; the result reports the matching names while explicitly returning `executionAllowed=false`, `gatewayExecutionAllowed=false`, and `readyForHumanConfirmation=false`. This endpoint performs reads only and persists nothing. Human choice validation is not authorization, and no Radarr/Sonarr add API is introduced.
