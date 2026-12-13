# J.A.R.V.I.S. 1.5.1 — Collection Intelligence contract

The MCP tool `vision_collection_audit` checks up to 100 caller-supplied, positive, distinct TMDb movie IDs against the complete read-only Radarr movie catalogue. It never writes to media services.

## Evidence and interpretation

- The caller supplies the collection name and exact list of movie titles and TMDb IDs. Vision **does not claim** to know whether the collection is canonical, complete, belongs to Disney/Pixar/Disneynature, represents a director filmography such as Christopher Nolan, or constitutes a whole franchise such as Alien.
- Exact TMDb ID matching only; never infer identity from title similarity. Duplicated catalogue IDs are ambiguous and cannot establish availability.
- `filePresentInRadarr` requires `hasFile:true`. A tracked item with `hasFile:false` is missing **from Radarr's tracked files only**. `notTrackedInRadarr` is not a global missing-media claim.
- `sourceUnavailable` and `fileStatusUnknownInRadarr` are never counted as confirmed missing.
- Counts reflect only the supplied list. `providedListExhaustive:false`, `canonicalCollectionVerified:false`, and `globalMediaAbsenceEstablished:false` always remain explicit.
- External source discovery (e.g. TMDb/Wikidata/TVDB) is a separate read-only step. A source must establish the canonical collection membership and its coverage before Vision can make any completeness claim about that collection.

## Tests

- Exact-ID successes and tracked-without-file status.
- Ambiguous duplicate ID response remains unverified.
- Unavailable Radarr never converted to an absence claim.
- Duplicated or invalid requested IDs rejected.
- No local paths, private credentials, downloads, or filesystem operations.

## Source-resolved collection membership

`vision_tmdb_collection` accepts a numeric TMDb collection ID (and optional language en/fr/es/it/de). It reads the exact collection using the configured TMDb API token and safe fixed-host HTTPS client, projects up to 100 unique movie TMDb IDs and titles, then audits those IDs against Radarr. Missing, invalid, duplicated or oversized parts never yield a verified collection. The resolved `membershipVerified` flag confirms only the TMDb collection response and member list **at request time**. It does not assert that every historical, upcoming, Pixar/Disney/Disneynature, director, or unofficial franchise work is included. Results distinguish missing from Radarr and missing from every media server.

An empty `parts` array cannot establish verified collection membership. Unavailable, disabled, oversized or incomplete provider responses retain their source status in the combined tool rather than being reduced to a generic absence result. Local Radarr result statuses are expressly scoped to Radarr, not Plex or Quven.

## Director filmographies

`vision_tmdb_director` reads a numeric TMDb person ID using the fixed-host, bounded TMDb API and `movie_credits.crew`. Only exact `job:Director` movie credits count, and up to 100 verified unique positive movie TMDb IDs are cross-checked against Radarr. Search for a person and verify their numeric ID before calling this tool; similar names are never merged. Missing or duplicate IDs, empty credits, or oversized filmographies do not produce verified membership. The result is a snapshot of credited movies in TMDb, not an exhaustive or complete lifetime filmography, not a producer/actor filmography, and never proof of absence across all media servers.

Before a director audit, `vision_tmdb_person_search` can resolve candidate persons using the pinned `/3/search/person` endpoint (FR/EN/ES/IT/DE). Results contain at most 10 IDs and display names from the first search page; `identityVerified:false` is preserved, and no biographies, tokens, or arbitrary upstream fields are returned. The client must select the correct numeric person ID before querying `vision_tmdb_director`.

A verified numeric TMDb collection or director credit list may be audited even when the external display name is absent or sanitized. In that case the audit uses an explicit identifier-only label (for example `TMDb collection #88` or `TMDb person #525`) while retaining the exact movie IDs and preserving the non-exhaustive and non-global absence qualifiers; no person or collection identity is inferred from that label.

Performance: each read-only Radarr catalogue snapshot is indexed once by positive TMDb ID before the requested movie list is evaluated. The index retains up to two entries per ID: one means a unique tracked movie, two mean ambiguous duplicates (including three or more source rows). Invalid or missing IDs are ignored for matching. This preserves conservative statuses while avoiding repeated full-catalogue scans for each requested film.

Summary counts now include `ambiguousExternalId` and `unverified`. The latter includes records with unknown file status, ambiguous duplicate Radarr IDs, and all requested records when Radarr is unavailable. Neither count is treated as proof that a film is missing from Radarr or from all media services. Tracked without a file and untracked in Radarr remain distinct.

A malformed Radarr catalogue response (no `movies` array), or a response carrying an explicit non-null `error` field, is treated as source-unavailable rather than a confirmed empty library. A well-formed `{"movies":[]}` response is still a valid empty Radarr snapshot. The audit never turns malformed upstream data into confirmed `notTrackedInRadarr` results.

Local Radarr titles, quality labels and codec descriptions are projected as bounded, control-character-free strings. Invalid display metadata is omitted without changing exact TMDb matching, confirmed `hasFile` evidence, or Radarr status counts; paths and arbitrary upstream fields remain excluded.
