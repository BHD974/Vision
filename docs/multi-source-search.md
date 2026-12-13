# Multi-source release search roadmap

## Search source vs indexer
- **Search source**: the service queried by ARR Manager (Radarr, Sonarr, Prowlarr).
- **Indexer**: the tracker/provider returning a release (for example C411).
- Display both separately; never imply that an indexer is the search source.
- The current movie search is Radarr-only. Labels reading `[Radarr]` are accurate for that endpoint, not evidence that Prowlarr is already connected.

## Planned integrations
1. **Prowlarr settings**: separately configured URL and API key, tested server-side, securely stored using the existing encrypted-settings approach. No credentials exposed to browser JavaScript.
2. **Prowlarr search**: use Prowlarr's search API with appropriate movie/TV categories and available identifiers. Normalize result title, size, protocol, seeders, indexer, guid/link, and `source: "prowlarr"`. Some results may not be directly grab-able by Radarr/Sonarr; do not silently treat Prowlarr's GUID as an ARR application's GUID.
3. **Sonarr library**: separate series/season/episode browsing with TVDb IDs when available. Sonarr interactive search must be scoped to the correct episode(s) or season, not just the series title.
4. **Combined results**: retain source provenance, optionally deduplicate equivalent releases while preserving all source entries and their download routes. Filtering is shared across sources; each result retains its own source-specific grab path.
5. **Manual grab**: Radarr/Sonarr interactive grabs use fresh server-side validation of the exact release and explicit user confirmation. Prowlarr results require a verified download route and appropriate ARR matching before enabling a grab. No automatic grabs, media edits, imports or deletions.

## Agreed behavior and storage boundary (November 2026)

- **Counterpart lookup** uses the complete release title and originating indexer name. File size, hashes and protocol can differ across APIs. Multiple distinct Prowlarr records sharing this identity prevent a Prowlarr-derived grab offer.
- **Display** keeps distinct Prowlarr records. The movie list combines source labels only for a single result per source with the same known size and protocol, an eligible Radarr result, and complete result lists.
- The requested movie must still be the current Radarr movie. Only use a real, freshly fetched Radarr release GUID and indexer ID for Radarr's existing manual grab endpoint. Never submit Prowlarr's GUID as a Radarr GUID. Ambiguous Radarr counterparts are not offered as direct grabs.
- A Prowlarr-only result with no Radarr counterpart is visible and filterable, but not yet directly downloadable through the existing Radarr grab route. The verification endpoint is read-only.
- **ARR Manager must never mount, read, scan, modify, rename, delete, or import files on the NAS.** No NAS credentials, file paths, shares, or storage mounts are required by ARR Manager. Radarr/Sonarr and their download clients manage downloads and media imports independently.
- Downloads are **always manually selected and confirmed** by the user. Radarr/Sonarr decide how to handle the downloaded file and whether it replaces an existing copy. Do not add duplicate-file checks in ARR Manager.
- For torrents, a known zero-seeder result remains ineligible for grab. Preserve the existing manual ability to select releases Radarr marks rejected for profile/score reasons.

## Current implementation in draft PR #12

- Encrypted Prowlarr configuration and connection test.
- Read-only Prowlarr movie search, with repeat observations deduplicated by source record and distinct releases retained.
- Server-side Prowlarr re-verification and read-only lookup for an exact Radarr counterpart.
- User-confirmed Radarr grab only when a valid Radarr counterpart is found, with a fresh Radarr check at grab time.
- Sonarr and direct Prowlarr-only grab handling remain future work; do not claim these are implemented.

## Why Prowlarr may show more
Prowlarr can query indexers independently of Radarr/Sonarr's configured categories, restrictions, availability, profiles, and search parameters. Compare the actual query, enabled indexers, categories and limits before assuming a provider is missing releases.

## Delivery order
- Current PR: clearly label Radarr-origin results.
- Next PR: Prowlarr connection settings and read-only search, with tests.
- Then Sonarr read-only library and interactive search, followed by safe manual grab.
- Finally combined results and verified Prowlarr-to-ARR download handling.

Production deployment remains an explicit user decision.

## First Prowlarr milestone

A server-side `POST /api/settings/prowlarr/test` probe checks `/api/v1/system/status` using the same authenticated, same-origin, private-network-only request safeguards as Radarr. JSON input: `{"url":"http://prowlarr:9696/","api_key":"..."}`. This **does not store credentials**, expose them in responses, query indexers, or enable Prowlarr grabs. Persistent encrypted settings and UI connection form come next.
