# Changelog

## 2.1.1 — Infinity Polish (release candidate)

- Correct season numbering, accept distinct genre aliases, and optionally read exact series genre metadata in bounded batches without a new index.
- Expose supported memory genres independently of saved preferences, distinguish explicit animation origin evidence and return redacted diagnostics for contradictory collection counts.
- Preserve strict read-only owner evidence. Missing watch counters, HDR10+ and physical file deduplication remain unproven. See [Plex live-first](docs/Plex-live-first-hotfix.md).

## 2.1.0 — The Infinity Edition (release candidate)

- Read current Plex movie status by exact owner and section over MCP and REST. Keep provider flags distinct from history, reject conflicting section evidence, and resume bounded background collection.
- Add independent encrypted DSM, Unraid and TrueNAS capacity connections. Make scheduling, notifications and thresholds configurable. Preserve existing sampling deadlines when editing other sources.
- Add isolated Recovery coverage for NAS credentials. TrueNAS requires a separate private CA mount. Review the [upgrade and rollback guide](docs/Infinity-2.1-upgrade.md) before enabling monitoring.
- Harden Sonarr preparation diagnostics, transfer identity and artwork, approval expiry and activity redaction. No automatic grabs.
- Add an offline evaluation suite with targeted replay and per-scenario measurements. Live appliance and assistant acceptance remains pending.

## 2.0.0 — The Infinity Edition (release candidate)

- ARR Intelligence and Seerr: exact target validation, bounded evidence, durable attempts and explicit consent; no automatic grabs.
- Portainer: retire delegated restart writes, preserve manual administrator control, add read-only topology and alert evidence.
- Global Playback: persistent bounded Plex collection, independent coverage, six history modes and resumable progress.
- Personal History: source-bound indexes and enrichment, combined timeline, grouping, evidence-aware series comparison and local recommendations.
- Memory Intelligence: typed, editable administrator preferences with provenance, revision and separate read permissions.
- Plex current movie watch status: independently verified owner scope, bounded expiring index, exact metadata filters, registered-admin controls and scoped MCP/REST reads. No inference of manual origin, completion, taste or historical playback from provider flags.
- Infrastructure Map, Media Intelligence and Sentinel/NAS: observed relationships, quality/edition/duplicate evidence, dated vulnerability signals, read-only storage metrics and deduplicated alerts.
- Recovery Center: opt-in supported Vision-owned encrypted backups and isolated Restic verification/extraction; local, SFTP and S3-compatible destination support. No automatic live restore or direct media access.
- Multi-Agent: optional local Ollama configuration and bounded public-only advisory routing with NVIDIA; private data is excluded from external advisory.
- Home Assistant: opt-in administrator-only exact light on/off confirmation contract, read-only discovery, no delegated operations.
- Infinity Stone branding and five-language interface. Preserve internal module identifiers and configuration names.
- See [upgrade and acceptance](docs/Infinity-2.1-upgrade.md). Isolated CI and real-provider acceptance remain distinct; release is subject to final approval.

## 1.7.5 — Operational Control & Playback Reliability (unreleased)

- Inspect actual Portainer risk and separate action-specific delegation from restart proposals. Allow exact read-only clock mounts as standard and require individual reinforced consent for exact read-only hosts/resolver mounts. Critical and unknown risks remain blocked.
- Retain Plex event genres, bounded batch enrichment and individual fallback; distinguish unknown and explicitly empty genres, source coverage and bilingual all/any filters.
- Coalesce active Plex scan refreshes, persist completion and failure evidence, resume bounded work and expose query-specific readiness, coverage and estimated progress. Explicit restart resets only the local index.
- Align shared MCP/REST guidance with risk levels, history evidence and bounded scan recovery. Preserve administrator preferences and exact consent.
- Preserve Seerr multiword percent encoding and bounded pagination; report reliable provider-wide totals and out-of-range pages without claiming complete search coverage.
- Synthetic regression coverage and live acceptance are separate. No automatic grabs, retries of uncertain actions or media-file writes.

## 1.7.4 — Operational Override & Control

- Recognize single Custom Format score rejections for profile minimum, equal or higher existing score, cutoff and minimum upgrade increment. Bind consent to provider evidence and warn about replacement at import.
- Validate nullable ARR mapping flags and reject ambiguous episode packs. Include verified Sonarr series identity and title when available.
- Manage delegation and human proposals individually under Portainer settings. Preserve manual commands and alert controls in Monitoring.
- Separate approval and conversational preflights, runtime readiness and credential requirements. Keep administrator instructions intact.
- Group animated series under Anime using Anime or Animation genres, with Sonarr type as fallback.
- Exercise bilingual Seerr page-two selection, exact delegated dispatch, policy conflicts and refusal handling with synthetic fixtures.

## 1.7.3 — Operational Fixes

- Correct multiword Seerr search encoding, add bounded pagination and report 4K, profile and account evidence.
- Align ARR eligibility, identity checks and explicit score consent. Report structured refusal causes.
- Distinguish delegated container controls from human proposals and check runtime state.
- Reuse HTTP and SQLite connections for larger Plex scans. Batch personal metadata and align bilingual filters with recommendations.
- Add Gateway upstream diagnostics and payload percentiles. Live acceptance remains pending.

## 1.7.2 — Operational Refinement

- Seerr: safe destination discovery, standard/4K and season choices, optional administrator defaults, fresh confirmation and durable receipt/readback. The original live search refusal remains unresolved.
- ARR: exact release selection, separate opt-in grab and eligible rejection override scopes, consent-bound evidence, fresh validation, single durable dispatch and bounded transfer/import correlation. No automatic grabs.
- Portainer: administrator Start and Restart controls, separate action-specific grants for preauthorized non-critical containers, fresh target validation and uncertainty reconciliation.
- Gotify: standalone proportional compact artwork, separate original link, Unicode-safe synopsis, category delay/priority and grouped notifications. Actual rendered image size depends on the client.
- Global Playback: fair bounded persistent scanning and six coverage-aware query modes.
- Personal History: bounded metadata enrichment, explicit genre all/any matching, local canonical identity checks, privacy-preserving recommendation ranking and configuration invalidation.
- Integration and download intelligence: configured inventory and health, RDT/DSM telemetry, Tdarr Free-compatible projections, ARR queue/history correlation and explicit unknown or conflicting evidence.
- Improve REST/MCP effective grants and response parity, bilingual catalogue identity, history pagination and bounded Sonarr search resumption; measure useful-response latency and strengthen persistent confirmation isolation.
- Align settings labels, switches, category delays and priority fields. Preserve multiple selections and existing save semantics. Respect keyboard focus, disabled controls and reduced motion. Settings navigation wraps on narrow screens. Integrated isolated Chromium acceptance passed at six widths and three palettes; real provider/client acceptance remains separate.

## 1.7.1 — Operational Intelligence

- Add opt-in delegation for Radarr, Sonarr, Lidarr and Seerr with single-use confirmation, current permissions and durable attempt tracking. Releases and eligible restarts still require human approval in Vision.
- Distinguish provider receipts, observed imports and unresolved outcomes. Keep Download Station read-only for assistants.
- Separate personal history from global Plex statistics. Report gaps, conflicting evidence, fresh scans and logical sizes. Compare music editions and track coverage with Lidarr.
- Audit TMDb cast and director credits. Isolate ambiguous catalogue IDs, restrict trend filters by permission and keep partial results when a provider stalls.
- Guard SQLite playback progress against stale pages. Report confirmed response latency separately from pending calls.
- Use compact Gotify artwork and keep conflicting operation evidence out of the pending action list.

See [administrator checks](docs/Operational-acceptance.md) before deployment.

## 1.7.0 — Reliability & Intelligence Edition

- Expand media discovery and music search, and distinguish personal history from server-wide playback.
- Improve MCP compatibility, human approval checks and infrastructure diagnostics.
- Refine Tdarr notification handling and improve reliability when services respond slowly.

## 1.6.2 — Quven personal MCP history

- Read the administrator’s own recent Quven playback via the explicitly enabled, profile-scoped `qva_` MCP key and the fixed read-only `recently_watched` tool.
- Remove the unnecessary Quven profile selector while retaining Plex and Jellyfin identity selectors; leave Quven REST integration settings unchanged.
- Isolate personal Quven indexes by MCP endpoint and key fingerprints, never fall back to server-wide REST history when personal reads fail.
- Report limited recent-history coverage accurately; no claims that absent titles are unwatched, and no MCP write tools.


## 1.6.1 — Quven profile discovery hotfix

- Discover observed viewer IDs even when display names are absent, include active sessions and improve bounded history coverage reporting.
- Quven must authorize viewer identity metadata; no name-based identity inference or global-history fallback.

## 1.6.0 — J.A.R.V.I.S. Universal Gateway

- Dedicated JARVIS settings, assistant-specific permissions, credential rotation and configurable execution guidance.
- Permission-filtered REST tool discovery and invocation alongside MCP.
- Personal playback profiles, bounded indexed history, grouped results and explicit coverage uncertainty.
- Consolidated media searches, permission-gated Seerr fallback and personal recommendations.
- Bounded execution metrics and category-specific import notification delays and priorities.
- Live assistant interoperability and deployment acceptance remain pending.

## 1.5.2 — Public-ready maintenance

- Neutralized personal test fixtures and private repository references.
- Removed nonessential image metadata and updated Gateway documentation.
- Prepared public release validation; no new Gateway capabilities.

## 1.5.1 — J.A.R.V.I.S. Expansion

- 42 scoped MCP tools for targeted library search, quality, history, collection audits and service health.
- Human-confirmed Radarr/Sonarr additions with persistent replay protection and no immediate search.
- Improved frontend loading, security checks and Gotify import/upgrade grouping.
- Live integration and performance acceptance remain pending.

## 1.5.0 — J.A.R.V.I.S. Awakening

- MCP Gateway, scoped assistant keys and human approval workflows.
- Read-only Web Intelligence: Wikipedia, Wikidata, TMDb and TVDB.
- Separate authenticated human confirmation for supported Seerr requests.

## 1.4.0 — Internationalization & Gotify Edition

- Interface languages: English, French, Spanish, Italian and German.
- English by default; persistent language preferences and independent Gotify notification language.
- Radarr movie editions extracted from filename edition markers.
- Grouped Sonarr episode notifications.
- Cumulative additions since 1.0.0: Jellyfin and Whisparr integrations, unified download monitoring (RDT-Client, qBittorrent, Synology Download Station), direct-link downloads through Download Station, and Portainer monitoring.

## 1.0.0

- Initial public release.
