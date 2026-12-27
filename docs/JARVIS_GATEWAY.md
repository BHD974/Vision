# J.A.R.V.I.S. Gateway — Vision 2.1.1

The Gateway exposes versioned read endpoints and proposals to independent assistants (Windows, Linux, local or hosted). It is **disabled by default** and runs no model, chatbot, agent, or autonomous workflow. No paid token billing is needed by ArrManager. An external assistant may have its own costs or connectivity requirements.

See [administrator checks](Operational-acceptance.md) for permissions, delegated
operations and acceptance. OpenUltron is the recommended client to evaluate.
Voice integration needs independent client testing.

## Setup

As an authenticated administrator, open **Settings → JARVIS**, enable the Gateway, and generate an independently revocable key. Give the key only the scopes required by the assistant. The plaintext is displayed once and can be dismissed or is removed on logout; ArrManager persists a SHA-256 digest rather than the plaintext. Revoke a key or disable the Gateway to immediately deny subsequent requests.

Use the HTTP header **Authorization: Bearer agw_…**. Neither an administrator session cookie nor ARR_MANAGER_ACCESS_TOKEN authenticates to Gateway endpoints. Serve the app behind your existing HTTPS reverse proxy if you access it over a network. Keep the key out of URLs, logs, screenshots and untrusted clients.

An example, with a locally held secret:

~~~sh
curl -H "Authorization: Bearer $ARR_GATEWAY_KEY" \
  https://your-arrmanager-host/api/gateway/v1/capabilities
~~~

## MCP connection

Enable both Gateway and MCP, grant the `mcp` scope and the scopes needed by each tool. Send HTTP POST JSON-RPC 2.0 requests to `/api/gateway/v1/mcp` with `Authorization: Bearer <key>` and `Content-Type: application/json`. Native clients must omit Origin. Supported revisions are `2025-11-25` (preferred), `2025-06-18` and `2025-03-26`. Initialize, send `notifications/initialized`, discover permitted tools using `tools/list`, and invoke them using `tools/call` with `name` and `arguments`. Tool discovery is filtered by granted scopes. Assistants cannot approve proposals. Separately delegated operations use `vision_operation_confirmation`. See [Human Approval Center](HUMAN_APPROVAL_MCP.md) for separate human confirmation. Client interoperability remains to be validated.

## REST tool connection

With Gateway and MCP enabled and the mcp scope granted, use GET /api/gateway/v1/tools to discover permitted tools and POST /api/gateway/v1/tools/call with a JSON object containing name and optional arguments (an object). Both use the same permission checks and dispatcher as MCP. For example:

~~~sh
curl -H "Authorization: Bearer $ARR_GATEWAY_KEY" \\
  -H "Content-Type: application/json" \\
  -d '{"name":"vision_status","arguments":{}}' \\
  https://vision.example.com/api/gateway/v1/tools/call
~~~

## Personal history and assistant compatibility

Select personal playback profiles in JARVIS before granting personal_history. Indexed and grouped results are bounded; absence does not prove a title was unwatched. Jellyfin playback snapshots are not chronological playback events. Recommendations require additional library and request permissions.

Quven history includes a `resume` object when freshly collected. It exposes the provider-reported position and positive duration in seconds (null if unavailable), with a state of `atStart`, `partialPosition`, `atEnd`, `positionOnly`, `inconsistent`, or `unknown`. A resume position is not elapsed watch time or proof of completion; only the explicit provider completion marker sets `completion`. Plex metadata enrichment is limited to Plex events, including in combined history. Conflicting historical and current external identifiers block the metadata attachment; missing current IDs never erase historical IDs. Current metadata is not proof of the identity or contents of a historical file. Existing indexed entries may lack resume evidence until refreshed. Resume changes alone do not add a new indexed play event; this uses the existing projected event identity, not a verified unique provider event ID.

External clients must support authenticated HTTP JSON-RPC with a supported MCP revision or use the REST contract through an adapter. OpenJarvis, AIRI, Hermes Agent, OpenClaw and Muse are interoperability targets, not certified integrations. No automatic model failover or credential sharing is implemented. Test each client with a dedicated least-privilege key before granting proposal permissions.

### Recommended assistant candidate: OpenUltron

[OpenUltron](https://github.com/codeWithNitish01/OpenUltron) is an open-source OpenJarvis derivative with a desktop and voice assistant, NVIDIA Nemotron inference through OmniRoute, and documented OpenRouter and Ollama fallback options. Hosted inference may be subject to quotas or charges.

Its tool-using agent framework supports external MCP servers over Streamable HTTP with bearer authentication. Vision interoperability is pending validation; the separate voice assistant's MCP dispatch and conversational approval support are not certified.

For an initial read-only test, enable Gateway and MCP, create a dedicated revocable key with `mcp` and the minimum read scopes, and configure the external server in OpenUltron:

~~~toml
[tools.mcp]
enabled = true
servers = "mcp-servers.json"
~~~

~~~json
[
  {
    "name": "vision",
    "url": "https://vision.example.com/api/gateway/v1/mcp",
    "token": "REPLACE_WITH_DEDICATED_GATEWAY_KEY"
  }
]
~~~

Keep the local JSON file private and never commit real credentials. Use a tool-enabled agent, verify initialization and discovery, then test read-only calls. The NVIDIA inference key is separate from the Vision Gateway key. Do not grant execution permissions based on voice recognition or client identity alone.

See [OpenUltron compatibility assessment](OpenUltron-compatibility.md) for limitations and acceptance tests.

## Endpoint contract

| HTTP | Route | Scope | Safe response |
| --- | --- | --- | --- |
| GET | /api/gateway/v1/status | status | Service, API version and read-only state |
| GET | /api/gateway/v1/capabilities | status | Supported scopes and simulation support |
| GET | /api/gateway/v1/integrations | integrations | Configured/unconfigured flags only; no connection probing |
| GET | /api/gateway/v1/libraries | libraries | Counts and a limited sample of 50 path-free films and series; music counts when available |
| GET | /api/gateway/v1/intelligence | intelligence | Existing Intelligence Core with bounded findings |
| GET | /api/gateway/v1/context?detail=summary\|detailed | context | Global bounded assessment and evidence-based review recommendations |
| GET | /api/gateway/v1/activity | activity | Sanitized existing Radarr/Sonarr history |
| GET | /api/gateway/v1/downloads | downloads | Queue availability and counts, never hashes or filenames |
| GET | /api/gateway/v1/trends | trends | Existing aggregate predictive readings |
| GET | /api/gateway/v1/playback | playback | Plex/Quven session counts without viewer identities |
| GET | /api/gateway/v1/storage | storage | Radarr aggregate storage statistics, no paths |
| GET | /api/gateway/v1/tdarr | tdarr | Tdarr node/resource summaries |
| GET | /api/gateway/v1/requests | requests | First page of sanitized Seerr requests |
| GET | /api/gateway/v1/objectives | objectives | Global Radarr/Sonarr quality goals without library paths |
| POST | /api/gateway/v1/actions/preview | preview | Simulation only, no execution |

The preview request is JSON with "kind" (film_add, seerr_request, quality_review, storage_review) and "title" (1–180 characters). The response contains a proposal, "executionAllowed": false, and "requiresHumanApproval": true. No generic Gateway execute route exists. POST /api/gateway/v1/actions/propose submits a human review request with the propose scope. Opt-in typed delegation instead uses vision_operation_confirmation through REST or MCP, as described below.

Read responses do not silently substitute zero for unavailable sources. Every remote read is time-bounded and preserves service availability. Libraries return an explicit 50-item sample limit. The global download availability is confirmed only when both configured queue sources respond successfully; a partial result retains the individual source availability. Use MCP tools for targeted library search, playback history, collection audits and integration health. Coverage depends on the connected sources. Future additions must use bounded, source-specific projections with their own scopes.

All authenticated administrative responses carry Cache-Control: no-store; keep key creation responses out of proxy/browser caches. The key display is removed when navigating away from JARVIS or when the session is lost.

The administrative routes /api/settings/gateway, /api/settings/gateway/keys, /api/settings/gateway/keys/:id and /api/settings/gateway/activity remain protected by the existing administrator session and origin controls. A key can access only its granted scopes. Up to 16 active keys are allowed; active keys are limited to 60 requests per 60-second window in a single process. Recent audit activity retains up to 50 entries. Separate in-memory execution metrics retain up to 512 samples with tool name, assistant ID, duration, response size and failure indicator, without arguments or response content. Restarting clears execution metrics and rate windows. An authenticated administrator can revoke a key without restarting.

Configuration persists under ARR_MANAGER_CONFIG_DIR/gateway.json (normally /config/gateway.json), using restrictive atomic writes. Corrupt configuration fails startup closed. Secure the persistent volume and your reverse proxy. Do not expose raw integration credentials, upstream URLs, NAS or media paths, torrent identifiers, or downloads to an assistant.

## Validation checklist

Check default-disabled/unauthenticated behavior, administrator management, key scope rejection, revoked key rejection, preview non-execution, and JSON persistence after a Docker update. Also verify the Theme Studio fix: pure-black top bar and sidebar, sidebar image pinned to the bottom of the viewport when scrolling, Vision banner dark overlay, and no separate cosmic character selector.

## Gateway context (0.8.2 development)

Context is an independent opt-in scope, and detailed findings use a strict allowlist excluding source-local IDs; the context scope grants neither execution nor approval.

### Targeted ARR queue observations

With the `downloads` and `mcp` scopes, call `vision_arr_queue` through MCP or POST `/api/gateway/v1/tools/call`.

```json
{"name":"vision_arr_queue","arguments":{"source":"radarr","movieId":42}}
```

For Sonarr use `{"source":"sonarr","seriesId":7,"episodeId":8}`. Use internal ARR IDs. The response counts matching queue rows and returns up to 20 observations. A partial scan with no match yields a null `mediaObserved`. A complete scan with no match describes the current queue only. Verify the exact release and subsequent import independently. Missing or inconsistent byte counters yield unknown progress.

Use `vision_arr_history` with the same Radarr or Sonarr IDs and the `libraries` scope to inspect imports. Follow `nextPage` even when the current filtered result is empty. The filter applies to scanned pages. An import for the same media may belong to a different release.

### Release and request evidence

Candidate codec hints come from title tokens only. Rejection hints classify up to 20 provider messages without returning their text. Compare custom format scores within the same ARR configuration. A higher score does not override a rejection or establish file quality.
A confirmed administrator grab can report `queueObserved: true` only when the ARR receipt download ID and target match a queue entry. Null means unverified, including missing IDs, timeouts and tasks outside the first page. Do not retry on that basis.

For a standard administrator TV request, pass the same `seasons` array of distinct positive integers (up to 100) to preview and submission. Omission retains full series behavior. A selected request needs matching season metadata and exact receipt evidence. Existing availability and duplicate guards still apply.
Full-media assistant proposals do not authorize a season subset. No new assistant write permissions are granted.

Seerr search errors distinguish `queryRejected` (check query and page), `endpointNotFound` (check API base path), `unexpectedRedirect` (check proxy routing) and `providerUnavailable` (check Seerr dependencies). Health alone does not establish search availability.

For an eligible candidate, repeat `vision_arr_release_candidates` with the same media IDs and the returned `selectionRef`. The selection uses its own bounded search cache (45 seconds). A changed provider identity, title, size, quality, language metadata, score, protocol, configuration or caller invalidates the comparison. A missing match does not prove absence from a truncated search.
Only a unique matching row is shown. This reference grants no permission, does not create an approval, and cannot replace fresh administrator grab checks.

### ARR monitoring and availability

The existing local search and detail tools expose provider-reported monitoring and quality
profile IDs. Radarr reports its availability threshold and current availability separately
from file presence. Sonarr reports its configured series type (including anime), monitoring
and canonical TVDB identity in series details. Unknown values remain null. Series completeness
separates episodes without files by monitored, unmonitored and unknown monitoring state,
over all matching episodes rather than only the returned page. These counts include unaired
episodes; they are not a wanted-download count. File absence, monitoring and release
availability are independent observations. No additional write permissions or searches
are enabled by these fields.

### Discover ARR addition choices

With libraries permission, call vision_arr_profiles with source radarr, sonarr or
lidarr and kind addOptions. Offset must be zero; each list is complete or unavailable,
with at most 200 validated IDs. Root labels are only the final folder component when
safe to display; a missing or duplicate label must be resolved by ID in Vision.
Quality and Lidarr metadata profiles are returned separately. A confirmed empty list
is not an available choice. Discovery does not authorize or perform an addition.
The confirmation tool still requires the exact IDs and fresh provider validation.

### Look up new ARR media before preparing an addition

Use vision_arr_lookup (libraries scope) with source radarr, sonarr or lidarr,
query as title or canonical tmdb:, tvdb: or lidarr: ID, and optional offset.
For Lidarr the ID is a MusicBrainz artist UUID. Lookup candidates are not local
files and do not authorize any action. Local membership is independently verified
against the configured service catalog; unknown or ambiguous evidence is not absence.
Follow nextOffset, ask the user to select the exact identity, then discover addOptions.
A fresh provider check and explicit confirmation still precede any delegated addition.

### Diagnose missing ARR media

Movie and episode detail responses include operationalDiagnosis, with independent
file, monitoring and availability/air-date evidence. Sonarr combines series and
episode monitoring: both must be true for effective monitoring. Series completeness
includes counts of aired missing, future missing and unknown air-date missing files,
and counts by mutually exclusive diagnostic assessment over the entire selected season
or series, not just the current page. Air dates must be explicit valid UTC; comparisons
use the server clock at second precision. A missing file with active monitoring and
an eligible availability/air date is a candidate for investigation, not proof of a
failed download or a matching release. Use the existing scoped queue and history tools
for additional evidence; do not initiate an automatic search or grab.

### Lidarr operational album and track diagnosis

vision_music_albums keeps its original artist-level pagination and adds
operationalDiagnosis and operationalSummary for the filtered local albums.
Album counts are provider statistics, not proof of missing individual tracks or
edition completeness. Supply the returned local albumId together with artistId
for exact track-level evidence; query and coverage are not accepted in this mode.
The artist and album ownership are checked before reading the album's tracks.
Track evidence distinguishes present, absent, unknown and conflicting file metadata;
counts cover the selected local album before pagination and file-state filtering.
Missing tracks do not prove failed downloads, and a provider file association does
not prove filesystem existence or external discography completeness. No writes.

### Portainer operational inventory

Use vision_portainer with no arguments to page Docker environments, or environment
for a bounded container inventory. Follow nextOffset; partial inventory cannot prove
absence. Container state and health are separate, and health inferred from the list
status is only a list observation. Supply environment and exact full containerId
for fresh Docker inspect evidence: runtime state, health, restart count, exit code,
OOM indication and state inconsistencies. No environment variables, mounts, labels,
raw error messages, health logs or private registry hostnames are returned. This read
never establishes restart permission or verifies an intervention.

### Retired container commands

The Gateway cannot start or restart containers or submit executable proposals.
Legacy confirmation IDs are useful only for reviewing existing attempts.
No policy, client or fallback can turn diagnostics into authorization.
Manual session-protected administrator controls remain available in Vision.

### Indexed history

Personal Plex and Jellyfin scans capture one provider connection for all pages. Index writes retain the captured connection fingerprint, never relabel observations using newly saved credentials, and reject known connection changes. Indexed responses recheck contributing connections after enrichment, recommendations and progress comparisons. This is not a guarantee against a provider replacing its content under unchanged credentials.

Combined indexed history reports coverage for every requested provider, including unavailable sources with unknown event counts (null, not zero). A matching empty index is distinct from an unavailable index. `matchedStatistics` counts matching indexed observations before pagination or grouping: completion evidence, movie/episode counts, known/unknown dates and genres, per-source counts and the top 20 normalized genre labels. Genre counts may overlap; repeated observations across providers are not deduplicated and Jellyfin observations are snapshots, not unique plays. No watched duration or complete history is inferred.

Grouped personal history uses compatible external media identities before local catalogue keys. Series TVDB/TMDB links are used only when the observed mapping is one-to-one; conflicting mappings remain unresolved rather than joining unrelated titles. Grouped genres combine observed normalized labels without duplicate aliases, and groups explicitly count not-marked-complete observations. Plex parent TMDB GUIDs can match Sonarr series. Existing provider genre evidence is retained when ARR cannot supply genres. Grouping does not deduplicate actual playback events.

Personal history collection no longer holds the identity/index mutex or Quven configuration write mutex across network requests. Identity changes advance an in-memory revision before reset; in-flight responses and index writes with stale revisions are rejected, including a change back to the original profile. Index mutations remain serialized locally. A single direct video collection permit prevents overlapping scans; concurrent indexed queries can read independently. Plex metadata is requested only for the captured Plex connection. Quven MCP additionally verifies its captured connection and configuration revision. No live provider behavior is claimed by these synthetic checks.

Plex metadata cache schema 1 invalidates older cached projections that could not distinguish omitted genres from an explicit empty provider array. A missing or malformed genre field remains unknown; an explicit empty Plex array is recorded separately from missing filter evidence and in indexed statistics. Existing nonempty catalogue genres take precedence. Plex lookup status distinguishes missing provider keys, lookup budget limits, unavailable responses and conflicting external identities. Concurrent refreshes merge only newly fetched metadata into the latest valid connection cache generation; old connection entries are not carried forward. The cache remains bounded and does not establish historical file identity or complete viewing history.

Personal Plex indexing fingerprints bounded provider history keys locally, without returning the fingerprint or raw key through personal history. Identical legacy observations can be upgraded once; provider-distinguished events for the same title and time remain separate. Provider keys are evidence of distinct records, not proof of unique actual plays. When keys are missing, exact projected-row deduplication remains best effort. Quven's recent profile history does not establish a unique event ID: its media ID is not treated as an event ID. Missing dates are retained, malformed skipped entries reported, and no older page is invented. Jellyfin validates raw page length and total before filtering observations, retains unknown completion when Played is absent, and distinguishes explicit empty genres from unavailable metadata. Its rows remain user playback snapshots, not chronological events. Personal, global and playback scopes remain separate; ARR enrichment requires libraries, recommendations additionally require requests. All provider observations remain partial; no absence proves unwatched, no watched duration is inferred, and real provider validation is still required.

Global Plex playback reports use a bounded, persisted, read-only catalogue/history index.
Catalogue and history scan completion are reported independently. A completed scan
only covers available provider pages, not an exhaustive lifetime history; counts
remain observed lower bounds and cached results can be stale. Crossed personal/global
queries bind the configured identity revision and reject results if it or the
provider connection changes during collection. Matched totals and known/unknown
logical size counts remain available even for out-of-range result pages.
Conflicting sizes for the same provider part ID remain unknown; logical bytes
are not necessarily reclaimable disk space.

Global playback exposes separate catalogue/history last-page timestamps and age
in seconds, including unknown freshness for legacy indexes. A completed index
requires an explicit refresh to collect current data. Repeating refresh=true during an
active scan resumes it (refreshCoalesced=true). To deliberately discard active local scan
progress, use restartScan=true with refresh=true, advance=true and page=0. Do not send
restartScan repeatedly. Global observation counts
distinguish missing viewers, missing dates and records without a current video
catalogue match. An undated observation prevents an inactivity match and makes
the last observed timestamp incomplete. Personal-only absence reports suppress
the additional global observation counters. Popularity and crossed results are
rankings of available indexed observations, never exhaustive viewing histories.

Duplicate Plex event keys with identical evidence are counted once. Contradictory
media, viewer or date evidence for a key quarantines that observation and every
affected media ID for the current scan. Affected titles cannot match absence,
crossed or inactivity filters. Positive observations remain visible with
incompleteness markers. Refresh clears the local conflict index; older indexes
need a refresh to benefit from conflict detection across their whole history.
REST and MCP use the same registry, validation and dispatcher. Global modes
require global_history; onlyMe, othersNotMe and notMe additionally require
personal_history. No caller-supplied identity override is accepted.

Music history accepts one to four Plex source pages per call, optional artist,
album and track-title filters, and inclusive UTC calendar dates. Statistics are
bounded to matched scanned observations; artist labels are not identities,
unique plays and listening duration are not established. A failed subsequent
page preserves already collected observations and returns the retry cursor.
Optional Lidarr lookup remains local and permission-gated; exact unique MusicBrainz identity is stronger evidence than a name-only candidate; changed
Lidarr connection settings invalidate the result. No personal listening history
is sent to external providers.

Music catalogue comparisons reject duplicated local album, track and artist IDs
as evidence rather than choosing an arbitrary first row. Deezer duplicate album
IDs are excluded within the returned page; inconsistent pagination blocks the
cursor. Per-page comparison summaries count candidate statuses, not verified
missing releases. Lidarr connection changes invalidate local comparisons.
All music tools retain their existing read scopes and never authorize downloads.

### Media identification and discovery

Use the same tool arguments over REST and MCP. Grant libraries for local
search, catalogue comparisons and collection or credit audits. Use
vision_search_media with mediaType, year and genre to narrow title matches.
Resolve remakes explicitly. A series match does not establish season or
episode availability. Check episode details separately. Seerr fallback needs
requests and searchSeerr. Duplicate candidate IDs suppress status evidence.
Use optional `seerrPage` (1–500, default 1) with `searchSeerr:true`, explicit
`mediaType` and `offset:0` over either REST or MCP. Repeat the same query and
filters with `seerr.nextPage`, even when the current page has no matching
items. `hasMore` describes provider pages, `pageLimitReached` signals the
safety bound, and `matchesTruncated` describes the current projection only.
Results are not a stable snapshot; keep canonical media type and TMDb ID
when comparing pages. Empty results never establish absence.
Verify a request by its request ID separately from file availability.

Resolve the person with vision_tmdb_person_search before passing personId
and optional language to vision_tmdb_actor (cast) or vision_tmdb_director
(direction). Check the returned person and scope. Empty, duplicate or
oversized credit sets (over 100) cannot establish membership. Use
vision_tmdb_collection for a known collection ID. Franchise names and
recommendations are discovery hints, never proof of a complete set.

vision_catalog_compare and vision_collection_audit distinguish
ambiguousExternalId from identityCoverageIncomplete. The latter means an
unidentified row prevents ruling out a match. Preserve unique positive
matches. Check catalogCoverage and page offsets before interpreting results.
A Plex or Quven sample cannot establish absence. No playback history is
required for these audits.

vision_discovery (intelligence) reads bounded Seerr trends without any
playback seeds. Only libraries enables ARR filtering and only requests
enables scanning request pages. Missing grants or incomplete sources leave
coverage partial. Candidates have unknown availability. Use web for TMDb
person search and libraries for the subsequent actor or director audit.

### Seerr preferences

In Integrations → Seerr, load a category and format, verify the authenticated
account and save or clear one folder. Only the administrator session can use
POST /api/settings/seerr/preferences. A server-side file stores keyed fingerprints.
No additional API grant is created.

For vision_seerr_options supply category regular or anime only when certain.
For ambiguous categories (including documentaries, concerts and shows), omit
category or pass ambiguous and ask. Use suggestedDestination only if the user
has no explicit preference. Missing or null means ask. Never silently substitute
a provider default. Use the exact destinationId and rootFolderRef in preparation.
Read the confirmationWarning before asking for fresh confirmation. Seerr may
auto-approve a request and initiate downloads. Discovery and saving are inert.

### Rejected ARR candidates

A selectionRef can identify a rejected candidate for comparison only. Rejections
are bound into a separate fingerprint. A changed reason invalidates it. The profileScore classification requires one recognized Custom Format reason as described in the score exception section. Treat unknown or mixed reasons as blocked.
Neither this classification nor a matching reference authorizes a grab.
The existing administrator approval path still rejects rejected releases.

### Seerr search refusal diagnostics

For queryRejected inspect diagnostic.upstreamStatus (400 or 422), page,
field and nextCheck. Only a single recognized validator path can identify a
field. Unknown covers proxy responses, malformed bodies and multiple errors.
No response text, credentials or search terms are copied into diagnostics.
The contract in seerr-team/seerr seerr-api.yml specifies query and optional
page and language. The upstream server/routes/search.ts handler uses numeric
page and defaults language to the locale. The 1.7.1 D08 report predates
these diagnostics. Compare a synthetic title at page 1 with the same request
in Seerr and correlate the status with the proxy and provider versions.
Keep D08 open until the refusal is attributed. No automatic retry. See [1.7.5 paging](SEERR_INTEGRATION.md#175-search-paging-contract) for nextPage, provider totals and pageOutOfRange.


## Operational Refinement — 1.7.2

The registry contains 54 tools and 28 scopes. The effective tool list is
credential-specific. Discovery, readiness, authorization and execution are
different concepts. REST and MCP use the same validated invocation envelope;
neither a visible tool nor a positive health check grants an operation.

### Typed delegated operations

Use the [confirmation contract](Operational-confirmation-contract.md) and
the schema returned by tools/list. Existing human proposals remain separate.

| Intent operation | Required execution scope | Additional condition |
| --- | --- | --- |
| film_add | execute_radarr_add | exact TMDb ID, folder, quality profile |
| series_add | execute_sonarr_add | exact TVDb ID, type, folder, profile, seasons |
| artist_add | execute_lidarr_add | exact MusicBrainz ID and configured profiles |
| movie_request / series_request | execute_seerr_request | account, media, format, destination, seasons |
| release_grab | execute_arr_grab | libraries, exact fresh selection; override requires execute_arr_override |

All delegated calls require mcp and current credential binding. Prepare the
exact intent, show the selection and consequences, obtain fresh affirmative
human consent, and confirm once. The server verifies the challenge, not the
actual spoken or written conversation. The assistant attestation is reported
separately from administrator approval. Rejection overrides cannot bypass
technical or unknown blocks. Read the original confirmation ID status after
a timeout; never retry an uncertain action or infer a new permission from a
successful read. Old movie_grab, episode_grab and container_restart intents
remain on the human-review path.

### Bounded results and privacy

- Sonarr pending release searches: repeat identical arguments only after
  retryAfterSeconds, within the reported budget. A pending result is not a
  rejection, and no search triggers a grab.
- Personal history: genreMode all (default) or any. Check genre coverage before
  interpreting matches; a missing genre is not a negative observation. Generic
  recommendation trends are ranked locally rather than sending personal seed IDs
  to a discovery provider.
- Global Playback: all and watched can return positive evidence during an
  incomplete scan. Absence, inactivity and crossed modes require appropriate
  coverage; scanFinished=false is not a complete negative result.
- DSM is observational for assistants, even if the administrator uses direct
  links or existing task commands in Vision. Never sum ARR queue and transfer
  counters without identity evidence. Tdarr Free missing metrics stay unknown.
- The 500 × 750 artwork target is a client-rendering target, not a server-enforced
  Markdown pixel cap. Check Gotify Web and mobile independently.

C01.1b remains open. To attribute the original D08 refusal, preserve a sanitized
status (400/422), page, query characteristics (length, encoding and language,
not the private text), recognized diagnostic field if any, provider version and
proxy/provider comparison using a synthetic query. Never capture authorization
headers, raw payloads, private URLs or personal titles. A successful alternative
search is not a repair of the original failure.

### ARR candidate flags

The response stays read-only. Per candidate, comparisonEligible means a scoped
selectionRef is available. grabAvailable denotes a normal accepted selection,
overrideEligible a recognized Custom Format score exception requiring separate consent and
both grants. Neither flag authorizes execution. Other selectable rejections
are review-only. Missing or contradictory target IDs and season packs cannot
produce a delegated reference. A fresh provider read remains mandatory.

### Portainer diagnostics

A scoped read reports the observed container state and health. Absence of a
healthcheck means unknown health. Risk classification is diagnostic only.
A stopped container does not establish operator intent. Never issue or recommend
automatic retries. Ask the administrator to investigate uncertain outcomes.

### Personal genre coverage

Plex parent and movie metadata are requested by unique positive keys, up to 16
per read and 256 per pass within the existing deadline and 32-request ceiling.
Unsupported batches fall back to individual reads. Partial results remain
unknown until an exact key and media type are confirmed. The cache and cursor
remain bound to the personal source. Check genreCoverage and metadata status
counts before drawing conclusions. genreMode=all requires every genre, any requires one. Historical Plex genres are preserved; unknown differs from explicitly empty.
Recommendation overlap uses the same bilingual keys. A missing personal TMDb
match is not proof of unwatched status. No global history is consulted.

### Seerr option evidence

The authenticated account ID remains the attribution key. accountAdmin reads
the Seerr ADMIN flag (2) when permissions are present and is null otherwise.
Personal names remain withheld. noVerifiedDestination means no validated folder
for this media type and 4K flag. It cannot establish why the list is empty.
Each regularProfile and animeProfile describes the configured default only.
Conflicting IDs or duplicate profile matches yield conflict. Missing evidence
yields unavailable. A missing label does not invalidate a configured numeric ID.
These fields do not select a profile or alter request or confirmation payloads.
Provider reference: seerr-team/seerr server/routes/service.ts and server/lib/permissions.ts.

### Gateway reliability and metrics

The shared tool dispatcher used by MCP and REST adds diagnostic.code
upstreamFailure and httpStatus 502 to HTTP 502 error bodies. Existing error
and arrFailure fields remain available. Neither success nor safety of retry
can be inferred from a failed response. Inspect the receipt before any decision.

The protected administrator endpoint GET /api/settings/gateway/activity returns
metrics.byTool from up to 512 recent in-memory samples. p95Ms includes all
calls, confirmedP95Ms only confirmed samples, usefulSearchP95Ms useful searches.
p95PayloadBytes and maxPayloadBytes count UTF-8 bytes of the first tool text
content, excluding protocol framing. Failures without content contribute zero.
A missing percentile is not a measured zero. This endpoint remains outside
assistant scopes to avoid cross-credential activity disclosure.

Tdarr node, resource, readiness and native cached statistics can differ in
availability. Accept nonnegative samples with status ok. A null value cannot
establish a file error or a licensing restriction. RDT progress and speed
describe the debrid provider. Downloaded bytes and estimated seconds describe
the local transfer when available. Do not combine them into a synthetic ETA.

### 1.7.4 • Single-release score exceptions

Show mediaTarget, localFile, selection, score, overrideReasons and possible replacement at import. Require execute_arr_grab and execute_arr_override, libraries and MCP access, fresh exact consent and accept_profile_score. Rejected rows keep grabAvailable false. A single matching minimum, equal/higher disk score, disk format cutoff or positive score increment can qualify. Signed Int32 scores use canonical decimal notation. Custom labels stay private. A changed reason invalidates consent.

The develop branches of Radarr and Sonarr (UpgradeDiskSpecification, ReleaseResource and ReleaseController) distinguish disk policy from reassignment. Absent, null or false shouldOverride leaves mapping intact. True and malformed values block dispatch. Quality cutoff, preference, revision and disabled upgrades exceed score-only consent. Packs, ambiguous mappings, unknown, mixed, blocklist, temporary and technical blocks remain ineligible. Never retry after reservation. Inspect status and distinguish submission, transfer and import. No profile edits.

### Global Playback scan coverage

Use scanState and coverageComplete instead of interpreting the legacy scanFinished traversal flag
as proof of coverage. scanTraversalFinished indicates exhaustion of the current task queue.
sourceCoverage identifies pending, in-progress, unavailable, covered and partial tasks.
sourceTrackingComplete is false for migrated indexes whose completed tasks cannot be reconstructed.
progressPercent is based on reported row totals and is null when reliable totals are unavailable.
Personal-only mode hides global history row totals and overall row progress. Quven remains outside
Global Playback; use the separate personal history integration. No scan proves lifetime absence.

Use queryScopeReady and queryCoverageComplete for the selected kind/library rather than waiting
for unrelated catalogue tasks. For personal comparisons, personalEvidence distinguishes observed
exclusive viewers or scoped absence from inconclusive evidence. resultEvidence distinguishes zero
matches in a covered scope from an incomplete result. A covered scope is only the available
indexed provider evidence, not lifetime history. Initial and unavailable responses expose
notStarted, busy or error states; preserve the reason code. Do not retry an error indefinitely.

### Gateway admission throttling (Infinity candidate)

MCP and REST share the existing per-key 60-request/60-second window and
global four-request in-flight limit. An authenticated admission refusal
returns HTTP 429 with the existing `error` message and additive fields:
`source: "gateway"`, `code: "gatewayRateLimited"` for window exhaustion
or `code: "gatewayBusy"` for occupied permits. For the former, `retryAfter`
and HTTP `Retry-After` contain the same actual remaining window seconds.
For busy, `retryAfter` is null and no Retry-After header is promised:
the permit release time is unknown. These are pre-dispatch Gateway
refusals, not evidence of upstream provider throttling. Clients should
reduce parallel reads, use bounded backoff, and never replay uncertain
writes automatically. The response remains non-cacheable.

The mandatory scoped guidance is shared by MCP initialization, the MCP
instruction tool and the REST instruction tool, even with optional native
guidance disabled. Clients should respect the indicated cooldown, reduce
parallel reads on busy, bound read backoff, stop on persistent failures and
never retry an uncertain dispatch. Provider throttling is distinct from
Gateway admission; respect both. Instructions do not grant permissions or
implement a client-side retry scheduler.

### Query coverage and identity evidence (Infinity candidate)

Global playback count and pagination confidence follow the requested
query's coverage (`queryCoverageComplete`), not the completion of
unrelated catalogue traversal. A missing library is not a certified
empty scope. Whole-index progress, freshness and historical limitations
remain separate; pagination may change when query coverage is incomplete.
Crossed playback reports the explicitly administrator-selected account
method without exposing its identifier. This selection does not verify
a provider administrator role. Combined personal history and Quven
profile-scoped history likewise report `providerAdminRoleVerified: false`.
No evidence establishes lifetime coverage or a shared provider account.

### Seerr candidate counts and destination evidence (Infinity candidate)

Search fallback reports `matchedCandidatesOnPage` after page-local
filtering and deduplication, and `returnedCandidates` after the output
cap. The provider's unfiltered `totalResults` is separate.
`filteredTotalResults` remains null and `filteredTotalVerified` false:
no full filtered count or absence is established by a single page.
Destination discovery reports `destinationCount`, not a confirmed user
selection; `destinationSelectionVerified` and `profileSelectionVerified`
remain false. A configured default profile needs a unique matching
provider row to establish `profilePresent: true`. Missing or unavailable
profile evidence yields `unverifiedDefault` with false or null presence.
Explicit contradictory 4K information excludes the destination; conflicting
default folder or default flag evidence prevents a default suggestion.
Exact destination reference binding, fresh validation, season consent
and the automatic-download warning remain unchanged.

## Infinity 2.1.1 — current tool and privacy contract

The registry contains 58 tools and 28 scopes. Older counts above are
historical. Effective grants, tool discovery and returned schemas are
authoritative; registry membership is not permission.

- `vision_plex_live_catalogue` requires `libraries`: live server, libraries,
  exact collections, inventory, title search, children, recently added,
  exact details and detailsBatch (up to ten IDs in one section).
- `vision_plex_watch_status` requires `personal_history`: verified owner
  current video flags, exact movie collections, seriesInventory,
  parentRatingKey and optional genreDetails. Read directly, without a
  manual status index. Missing or contradictory counters stay unknown.
  Follow nextOffset and report per-call evidence, not lifetime or atomic
  completeness. Use exact IDs, not inferred franchise title matches.
- `vision_memory` requires `memory_read`: supportedGenres describes
  available categories; entry describes saved administrator preferences.
  Current provider flags are not play events, completion records or
  preferences. No action authorization follows from a preference.
- `vision_public_advisory` requires `public_advisory` and explicit consent
  to a fixed public topic. No personal, confidential or unclassified
  context, arbitrary user text or private-to-cloud fallback.
- `vision_status.buildSha` identifies the compiled source when supplied
  at build time; it is not the image digest.

Portainer delegated restart and assistant restart proposals are retired.
Manual administrator controls remain separate. Recovery and Home Assistant
commands are administrator-only, not Gateway execution tools.

See the [current Plex contract](Plex-live-first-hotfix.md) and
[upgrade and rollback guide](Infinity-2.1-upgrade.md).
