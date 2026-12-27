# Conversational confirmation preparation

The shared MCP and REST tool `vision_operation_confirmation` requires `mcp`
and at least one explicitly granted delegated operation scope. Each request
rechecks the exact operation's current scope and authenticated credential.

- `prepare`: generates a random 128-bit challenge ID and persists the exact
  typed intent for five minutes.
- `discard`: requires the same credential, ID and exact intent. Removes
  the challenge atomically under a dedicated lock. Replay is rejected.

A domain-separated MAC authenticates the challenge using the credential digest.
Neither the bearer token nor its digest is stored in the challenge document.
Expired records are pruned on the next change, with bounded global and
per-assistant capacity. Structurally invalid storage fails closed.

Radarr and Sonarr preparation now validates the exact identity, absence from
local catalog, selected root folder and quality profile, and explicit Sonarr
seasons using the existing human-review checks. Signed provider evidence is
returned with `provider_validated: true` only for verified choices. Lidarr
resolves MusicBrainz identity, existing artists and all three configured
choices. Seerr verifies the media, seasons, availability, account, server
and explicit `root_folder` (required, even when server ID is zero). No
provider write or human confirmation is simulated by preparation. For verified delegated
Radarr, Sonarr, Lidarr and Seerr operations, `execution_available` is true. After the user
explicitly confirms, call `confirm` with the exact intent, confirmation ID and
`assistant_attests_user_confirmation: true`. Vision cannot verify the human
conversation independently. The challenge is consumed once, the installation
and selection are revalidated, and a durable attempt is written into the same
inbox as human dispatches before a single POST without search. The receipt is
verified against the selected TMDb identity. A failed dispatch is uncertain;
never retry automatically. Sonarr preserves the chosen series type and exact monitored seasons,
disables searches, and verifies season monitoring in the receipt. Lidarr and Seerr reuse their
serialized creation paths, recheck signed selections, and reserve in the shared inbox just
before sending. Lidarr retains the canonical MusicBrainz UUID in its internal target source
(numeric ID zero is a sentinel, never a provider ID). Seerr overlaps are tracked by TMDb
identity and seasons.

Assistant workflow: discover the tool with the required MCP and operation scope;
prepare the exact intent; display the verified selection and consequences; wait
for fresh explicit affirmative consent; then confirm with the original ID and
unchanged intent. On refusal, discard. Never manufacture consent, reuse a
consumed challenge, or retry an uncertain write. Seerr can trigger downstream
downloads according to its own configuration; disclose this before consent.
An attestation is not a human decision, and the execution history reports
the authorization source separately. The read-only action status takes only
the original confirmation_id, requires the current operation-specific grant,
and returns only the caller's attested attempt. It never authorizes a retry.
Human-review proposal status and lists exclude attested operations even if the
caller has the propose scope. The administrator inbox retains both sources.
A missing record is not proof of failure or absence from the upstream service.

Release validation must include real Sonarr season and episode monitoring,
configured Radarr/Lidarr profiles and folders, and Seerr account attribution.
Simulated receipts validate the contract but not upstream version semantics.
The reservation is the authorization and installation boundary: revocation,
service removal, URL or API key changes before reservation block dispatch
without recording an attempt. A request already reserved may still complete
against the verified installation snapshot. Unknown outcomes remain protected
from replay across Gateway origins and restarts. On Unix the journal commits
the synchronized temporary file and synchronizes its parent directory before
dispatch. A missing or malformed receipt is not a failed operation: retain
the attempt, inspect the provider independently, and never retry it
automatically. A submitted release without queue evidence is not proof of
download or import. Inconsistent or duplicate release evidence fails closed.

Supported addition/request kinds: film_add, series_add, artist_add, movie_request, series_request.
Seerr destination zero and Sonarr season zero are permitted. Seerr seasons
must be positive.

### Delegated grabs and retired container controls

The MCP initialization and vision_get_instructions responses share one guidance renderer. REST tool calls and MCP use the same permission checks. Administrator preferences are preserved. A valid delegated confirmation does not need a second Vision approval. A human proposal is a separate workflow requiring its own authorization.

For rejected candidates, require overrideEligible=true and show overrideReasons with mediaTarget, the local file and possible replacement. Set accept_profile_score only for an explicitly selected score exception. Reject stale or changed evidence. Read the [detailed list of exceptions](JARVIS_GATEWAY.md#174--single-release-score-exceptions).

Portainer is observation-only. The administrator can still operate containers manually.

The exact `release_grab` intent requires `mcp`, `libraries` and `execute_arr_grab`. An eligible rejection override additionally requires `execute_arr_override` and explicit consent bound to the exact rejection evidence. Unknown or technical blocking reasons must not be bypassed. The provider candidate, media/season association, queue and installation are revalidated before the durable single dispatch. A receipt is not evidence of download or import.

The retired container_control intent and executable restart proposals are denied.
Legacy grants cannot authorize a command. Historical status requires the matching
origin and credential and current MCP and Portainer read access. An uncertain
receipt may be reviewed by the administrator without sending a command.

Human release reviews remain available. No assistant may approve its own proposal.
Download Station stays observational for assistants.

Automated loopback coverage exercises all four providers, exact consent,
concurrent confirmation replay, receipt readback and the shared Seerr/human
attempt boundary. Tests use disposable state and do not touch real libraries.

For Radarr, Sonarr and Lidarr, public preparation evidence exposes only a root
folder label (or null); the exact root path remains in the signed server-side
record for revalidation. Use the root folder ID in the intent, not the label.
Seerr supports opaque destination discovery in the 1.7.2 candidate. Call
`vision_seerr_options` with `mediaType` (movie or tv) and `is4k` (boolean);
the read-only tool requires the explicit `execute_seerr_request` grant and
returns the authenticated account ID, destination IDs, safe folder labels and
`rootFolderRef` values. Copy the chosen reference into `root_folder` of the
unchanged movie_request or series_request intent. Do not invent references or
infer another account. The reference binds credential, installation, account,
media type, format, server and folder; preparation resolves it from fresh
choices, and confirmation checks the signed selection before the existing
provider revalidation. References are not authorization or consent. Legacy
explicit-path intents remain compatible. Real Seerr compatibility and the
administrator defaults are not established by this development change.

### Seerr receipt observation (1.7.2 candidate)

After delegated submission, Vision stores the validated receipt before attempting
a bounded read-only GET of the exact request ID. The optional `seerrReadback`
object distinguishes confirmed observation, request approval and media
availability. Unknown or inconsistent readback does not erase the durable
submission receipt and never permits another POST. The status action retains
its durable-receipt semantics and, for new bound Seerr submissions, also returns
fresh read-only observation. If the stored installation binding is absent or
invalid, observation remains unknown. Series season availability requires a
unique matching provider season row for the requested format; aggregate media
status never establishes individual season availability. This is not a guarantee
of download or import completion.

### ARR refusals

The existing error text may include a sibling arrFailure code. permissionDenied
covers insufficient delegated authority, consentMismatch an incompatible score
choice, rejectionIneligible an unrecognized or mixed rejection. providerUnavailable
means no usable provider response. selectionChanged means the scoped reference
no longer resolves uniquely, including a missing target. identityMismatch means
contradictory media evidence. confirmationExpired requires an authentic retained
confirmation past its lifetime. Removed or foreign records remain indistinguishable.
References have no independent time limit. Do not retry automatically.
