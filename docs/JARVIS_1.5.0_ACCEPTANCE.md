# Vision 1.5.0 — J.A.R.V.I.S. multi-tool acceptance scenario

## User request
> « Regarde ce que j'ai vu comme séries documentaires du genre crime, regarde ce qu'il y a de disponible sur Prowlarr ou Sonarr en VF et propose-moi des titres à ajouter. »

## Required pipeline
1. Read Plex / Quven / Jellyfin watch history through authorized Vision tools. Distinguish watched from merely present; incomplete history must remain unknown.
2. Extract crime / true-crime documentary themes, genres and series preferences from grounded metadata, without inventing personal preferences.
3. Search Discovery and check known library/request identities; unavailable catalogs must not mean absent titles.
4. Query authorized Sonarr / Prowlarr interfaces for actual available releases. Validate languages and preferred VFF / VF / MULTi using reported metadata. Filename labels alone provide tentative language evidence, never verified audio tracks.
5. Produce bounded, deduplicated and explained recommendations with explicit availability, sources, season completeness and uncertainty.
6. Ask for explicit human selection and submit a minimal, structured proposal to the Human Approval Center. Do not start a search/grab, add series, download or change configuration before approval.
7. Approved actions require separate server-side execution with identity revalidation, least-privilege rights, exact target parameters, idempotency and audit logs. Approval currently records decisions only and **does not execute**.
8. Test text and real local French speech with OpenJarvis; successful MCP calls alone do not prove voice or model orchestration.

## Negative acceptance cases
- An inaccessible history source cannot assert never watched.
- Sonarr/Prowlarr unavailable cannot report release availability.
- Incorrect language labels or absent audio tracks cannot assert verified VFF.
- Expired/refused/revoked/duplicate proposal cannot execute.
- One client must not exhaust the shared Human Approval Center.
- Existing Seerr policy: full series only, never silently request individual episodes.
- No paid service, cloud AI dependency, public Gateway exposure, deployment, merge or publication without approval.

## Current implementation status
- Read-only local library, movie, series, episode, music, Discovery and Media Doctor MCP helpers are under review.
- Complete search-to-recommendation orchestration, live release validation, individual watch-history reasoning, and approved-action execution are **not implemented**.
- This is a release acceptance target, not a feature claim.

## Web Intelligence — approved scope
- Native Rust integration, optional read-only MCP tools, no additional container.
- Wikipedia and Wikidata public read APIs; TMDb and TheTVDB optional user-supplied credentials according to provider terms and access requirements. No bundled secrets or mandatory paid provider.
- Independent provider activation, dedicated Gateway permission, encrypted credentials, redacted diagnostics, bounded requests and cache, five supported UI languages.
- Fixed allowlisted provider endpoints; no arbitrary URLs, private network access, untrusted redirects or arbitrary query execution. Treat retrieved content as untrusted data, never instructions.
- Return source links, canonical identifiers, language, coverage and uncertainty; do not infer missing titles from incomplete catalogs. Never send local history or credentials to unrelated providers.
- Acceptance: compare Disneynature and numbered Disney animation classics against local libraries, distinguish regional numbering and editions, and report missing titles without adding anything. Cross-check TMDb/TVDB identities where configured.
- Verify current provider API contracts, licensing, attribution and quotas before implementation. Include security tests and real OpenJarvis orchestration in final acceptance.
- Implementation belongs to phase 1 before performance and final security audit; currently planned, not implemented.

## Wikimedia implementation baseline (phase 1)
- Three new MCP tools under independent `web` scope: `vision_wikipedia_search`, `vision_wikipedia_read`, `vision_wikidata_search`.
- Server-side fixed-host, DNS-pinned, credential-free HTTPS GET; explicit Wikimedia host and language allowlists; redirects and proxies disabled; 12-second timeout; 512 KiB maximum JSON response.
- Wikipedia read returns up to 6,000 characters of article source (wikitext), marked untrusted and possibly truncated; not a full-page parser or collection completeness engine.
- Raw providers' results are projected through a strict output field allowlist, capped at 10 entries with canonical source links. Inaccessible sources return `unavailable`, never "no missing titles".
- No TMDb / TVDB requests or credentials implemented yet; they remain planned and optional. A user must explicitly grant the new `web` Gateway scope. No real OpenJarvis integration proof yet.

## Per-provider settings (phase 1)
- Administrator-only `GET/POST /api/settings/web-intelligence` accepts per-provider enable switches. Wikipedia and Wikidata default to disabled until enabled; a separate Gateway key also requires the `web` scope.
- Optional TMDb read access token and TheTVDB project API key/subscriber PIN are stored encrypted at rest in `/config/web-intelligence.enc` using an HKDF purpose-separated authenticated key. Responses expose only configured booleans. Missing/corrupt encrypted settings fail closed at startup; never silently reactivate providers.
- Enabling a credentialed provider requires its configured key. No TMDb/TheTVDB network tool or UI controls have yet been connected to these settings.

## Web Intelligence administration UI
- An independent Web Intelligence section is displayed under Options / Gateway. It supports provider toggles, user-provided TMDb and TheTVDB keys/PIN, explicit credential clearing, and configured/not-configured indicators.
- Password inputs are never filled from server responses; logging out clears temporary input values and settings.
- The UI labels are translated into EN, FR, ES, IT and DE, including the independent `web` Gateway scope. Saved passwords never appear in tool results.

## Credentialed metadata searches (phase 1)
- `vision_tmdb_search` (TMDb v3 `GET /3/search/multi`, first page, movie/TV only) uses an administrator-configured Read Access Token in an HTTP Authorization header, never as URL parameter. Language restricted to the five supported locales, adult results excluded.
- `vision_tvdb_search` (TheTVDB v4 `POST /login` with project key and optional subscriber PIN, then `GET /search?query=&type=series|movie`) uses a session bearer token held only during a call. No API credentials leave Vision. No login caching yet; repeated searches will authenticate again. Attribution provided for TheTVDB results.
- Both tools require `web` Gateway scope and provider activation. Fixed API hosts, pinned public DNS, disabled redirects/proxies, bounded JSON, 12-second per-request timeout, source URLs and minimal output schemas. Metadata search is not proof of collection completeness.
- TheTVDB v4 keys are project-scoped and may require a subscriber PIN/licensing; no bundled project key and no mandatory subscription. APIs require live configuration and provider-contract verification before a feature can be marked accepted.

## External-ID local catalogue comparison
- New `vision_catalog_compare` under `libraries` permission, maximum 40 canonical movie TMDb IDs and series TheTVDB IDs per read-only batch. Callers must identify titles against source metadata first; Vision compares exact supplied IDs, not fuzzy names.
- Reports file present, tracked without file, untracked in Radarr, tracked/untracked in Sonarr, or source unavailable. No claim about global absence from Plex, Quven, Jellyfin; Sonarr tracking does not prove complete seasons.
- Two catalogue requests only, bounded 12 seconds per source, no raw paths or service credentials, no media changes. Identifiers remain caller-supplied and unverified by this helper; real Disney classics and Disneynature checks will need authoritative list reconciliation and regional numbering tests.

## Installation-independent release intelligence

- Read configured ARR custom formats and quality profiles dynamically; never require particular format names, languages, codecs or naming templates.
- Preserve user naming settings. Treat filename markers as optional evidence, not proof of audio tracks. MULTi alone does not establish French audio; VOSTFR is not French audio; FRENCH does not establish VFF.
- Prefer actual file MediaInfo for installed media and structured ARR release metadata for candidates. Keep unknown values explicit.
- Test different languages, arbitrary custom format names and installations with missing integrations. The owner's French naming templates are examples, not defaults.

## Dynamic ARR policy inspection

- Gateway tool `vision_arr_profiles` requires the existing `libraries` scope and a specific Sonarr or Radarr source.
- Read `/api/v3/customformat` and `/api/v3/qualityprofile` independently through the configured pinned ARR client. Do not copy API keys or paths into MCP responses.
- Preserve arbitrary user-supplied custom format names and per-profile format scores. Paginate 50 at a time; separately flag truncated conditions and quality items. Never interpret a name as proof of the audio streams in a Prowlarr release.
- Every read remains optional and does not change ARR configuration, rename files, search/grab, or modify profiles. Negative tests: unconfigured providers, unavailable endpoints, unknown profile values.

## Candidate release policy advisory

- `vision_release_policy` compares a caller-supplied release title to the **names** of the installation's ARR custom formats, with an optional selected quality profile ID. It is advisory only: even an exact label in a title does **not** establish that the ARR specification matched or that the stream contains a particular language.
- Fetch both policy endpoints independently through pinned configured ARR clients. Only output names, IDs, numeric profile scores and explicit uncertainty; never raw credentials, release download URLs or private directories.
- Do not sum scores, rank candidate acceptability or trigger grabs. Matching profile IDs are local to the selected ARR instance. Missing matches do not establish noncompliance. Integration tests and genuine metadata evaluation are pending.

## ARR-owned interactive release evidence

- `vision_arr_release_candidates` calls the existing authenticated read-only Radarr movie or Sonarr episode interactive search with explicit local IDs. The existing handlers validate the requested movie or episode before searching. A Gateway timeout caps each upstream operation at 60 seconds; slow indexers can produce an unavailable response.
- Return only projected release title, quality, size, optional ARR-reported languages, optional ARR custom-format score, upstream rejection and a bounded movie-ID coverage summary; never release GUID, indexer key, download URL, release raw body, or grab capability. At most 50 displayed entries.
- ARR language metadata is an upstream classification, **not an examination of audio tracks**. Upstream `rejected=false` means ARR did not reject that item at that moment; it does not certify identity, language, or eligibility for a grab. Unknown and absent fields stay unknown.
- Tests must include wrong IDs, spoofed release titles, rejected/unrejected entries, absent language metadata and duplicate releases; real ARR integration checks remain pending.

## ARR candidate and quality group consistency

- Preserve nested quality-group member IDs, names and individual enabled flags, without inferring which release is compatible. Bound every group to 25 members and mark group truncation explicitly.
- If an ARR release reports `rejected=false` but also contains rejection reasons, report `conflictingMetadata`, not an accepted candidate. Expose only rejection counts, never raw reason text or indexer secrets.
- A present but empty or unusable language array does not establish language classification. Displayed count reflects actual projected candidates, and truncation includes both upstream and Gateway limits.

## MCP client contract

- Advertise mutually exclusive source-specific release search identifiers in the tool schema, matching server-side validation. Clients must not send a movie ID to Sonarr or episode IDs to Radarr.
- Proposal tool descriptions explicitly state that approval records a decision only. No execution is implied by a successful proposal response.

## Typed proposals (execution disabled)

- `vision_propose` and the authenticated REST proposal route optionally accept a `target` object with `mediaType`, `externalId`, and `source`. This is a declared, caller-supplied catalogue identity, **not** an independently verified identity.
- Accepted typed identities: Radarr film addition requires `movie` + TMDb, and Seerr request requires `movie` or `series` + TMDb. Invalid combinations, unknown providers, zero IDs, and arbitrary action URLs fail closed.
- Older proposals without a typed target are still readable and reviewable. They do not become automatically executable. No action dispatcher, execution permission, or automatic integration writes are introduced in this stage.
- Administrators see the proposed target in the Human Approval Center alongside the justification and consequences. Further implementation must validate the provider identity and destination against current service state immediately before execution and record an idempotent audit result.

## Mandatory AI-agnostic architecture (since 1.5.0)

Vision must remain usable without AI and independent of model, provider, hosting location and voice/text interface. External assistants integrate through documented, versioned REST/MCP contracts, directly or through adapters. All clients share the same server-side permissions, validation and human approval requirements. Breaking contract changes require explicit versioning or a migration path.

Reference client acceptance: OpenJarvis and Muse (both pending). Verify discovery, authenticated reads, quality review, cross-source recommendations, proposal submission, denial of unauthorized writes, and accurate reporting of approval/execution state. Record client versions, adapters, supported transports and limitations. Do not claim universal direct compatibility or successful client tests before validation. Voice processing remains the client's responsibility.

## Cross-assistant pending proposal deduplication

- While a proposal remains pending, the Human Approval Center refuses a second proposal with the same kind and case-insensitive title. For typed targets, it also refuses the same kind, media type, source and external ID even when assistants supply different titles or translations. This is only duplicate suppression, **not verification** of the caller-supplied identity.
- Refused, expired, cancelled or approved proposals no longer count as pending duplicates; no approved decision authorizes an execution or a retry.
- Contract test: OpenJarvis and Muse clients may propose different display titles for the same TMDb target, but Vision must retain one pending review item and return an explicit conflict for duplicates.

## Identity-safe pending deduplication

- Typed proposals deduplicate against another pending typed proposal only when kind and the complete typed identity (media type, source and external ID) match. Two distinct canonical identifiers with the same title remain distinct proposals for human review; a title is not verified identity.
- Legacy text-only proposals continue to deduplicate against other legacy proposals of the same kind by case-insensitive title. A typed proposal and a legacy text-only proposal are not silently treated as identical, even if titles coincide.
- All approved, expired, refused and cancelled items remain terminal decisions, not reusable execution authorizations. No integration actions are executed in this stage.

## Explicit approval-versus-execution response contract

- The proposal and decision REST responses retain `executionAllowed:false` for existing clients and add an `execution` object: `state:not_executed`, `executionAllowed:false`, `executionAttempted:false`, `requiresSeparateExecutionAuthorization:true` and `humanDecision` representing the current status. The authenticated inbox advertises `executionSupported:false`.
- A successful `approved` decision is **not** an execution event; assistants must show "approved, not executed", never "added", "downloaded", "restarted" or "completed". This applies equally to MCP and REST callers, local or cloud.
- No write-capable integration dispatch is enabled by these response changes. A future executor must have separate authentication, strict downstream identity and destination verification, idempotency and an auditable result.

## MCP notification fail-closed validation

- MCP requests without a JSON-RPC ID are accepted only for `notifications/initialized`, with absent or object-valued parameters. Other methods lacking an ID, especially `tools/call`, are rejected with JSON-RPC `-32600` and never dispatched.
- Tool exposure remains scoped per Gateway identity. Notification processing cannot submit proposals or invoke integrations, regardless of the model or transport adapter. This does not enable execution.

## MCP request envelope

- Reject non-object JSON-RPC envelopes with `-32600` before dispatch, alongside existing checks on protocol version, method and ID. Bare arrays, strings and numeric bodies are invalid even if they contain text resembling valid RPC fields.
- A valid notification acknowledgement still requires the specifically permitted `notifications/initialized` method. The rejected-envelope path never executes an action.

## MCP version negotiation (pinned protocol)

- Version 1.5.0 only advertises and accepts `2025-03-26` in the MCP `initialize` handshake. Unsupported protocol versions fail explicitly with JSON-RPC `-32602`, instead of silently appearing compatible. Future versions may add a documented negotiation policy and client adapters.
- The acceptance check is transport-level only: successful initiation does not establish an OpenJarvis/Muse integration test, nor any write or voice capability.

## MCP method/parameters envelope hardening

- `notifications/initialized` with an explicit request ID is a malformed notification and receives `-32600`; only the id-less form may receive HTTP 202. This prevents a false successful JSON-RPC call response.
- `tools/call` requires an object-valued `params` with a string `name`, before scoped catalogue lookup; malformed arguments return `-32602` and never dispatch a tool.

## MCP tool argument object requirement

- Every `tools/call` requires `arguments` to be a JSON object; absent arguments default to an empty object, preserving parameter-free reads. Arrays, strings, numbers, booleans and explicit null are rejected with `-32602` before dispatch, including for `vision_propose`.
- Tool-specific validators remain authoritative for field content, scopes and actions. This guard prevents mismatched input types from reaching a proposal or provider handler.

## MCP read-method parameter shape

- `ping` and `tools/list` accept absent or object-valued `params` only. If `params` is explicitly an array, scalar or null, they fail with `-32602` rather than reporting a successful tool discovery. The scope-filtered catalogue is unchanged.

## MCP proposal end-to-end automated contract

- A positive MCP `tools/call` for `vision_propose` is exercised with a dedicated scoped key. The returned MCP text content must decode into the same server-side proposal envelope as REST: a pending human decision and explicit `executionAllowed:false`, `execution.state:not_executed`, `executionAttempted:false`.
- This confirms proposal creation through MCP, **not** downstream Radarr/Sonarr/Seerr execution. Real assistant interoperability and voice validation remain pending.

## MCP human decision + forbidden execution route regression

- The end-to-end test starts with a valid `vision_propose` MCP tool call, then approves **that exact proposal** through the authenticated administrator endpoint. The decision must still report `executionAllowed:false`, `execution.state:not_executed` and `executionAttempted:false`.
- Gateway `POST /api/gateway/v1/actions/execute` remains absent (`404`) even for an approved proposal. This proves the existing implementation will not mistake human approval for downstream action execution; it does not implement a future executor.

## Current phase 1 update — separate Seerr execution

This section supersedes earlier implementation-status statements about Seerr execution and provider availability; historical sections above describe incremental stages. Wikimedia, TMDb and TVDB search tools are implemented, with live provider checks pending. The authenticated dashboard now supports separate human dispatch of fresh typed Seerr proposals, using the existing destination and account confirmation. Approval alone remains inert; Gateway/MCP cannot dispatch. Other proposal kinds remain review-only. A durable attempt marker prevents replay, including across proposals with the same typed target; a verified request ID is recorded on success. Uncertain outcomes require manual inspection. No live OpenJarvis, Muse or Seerr acceptance is claimed.
