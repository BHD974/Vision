# J.A.R.V.I.S. 1.5.1 — Playback history contract

The `vision_watch_history` MCP tool reads existing Plex or Quven history, with **no write operations**. It accepts a required source (`plex` or `quven`), optional page, a bounded multi-page scan (`pages`: 1–4), query, kind, and inclusive UTC calendar dates (`after` / `before`). Each call scans at most 200 source events and shares a 12-second deadline.

## Guarantees and limits

- History events are **server-wide**, not proof of any particular user's viewing.
- The Gateway returns a small allowlisted event projection without account, username, email, or local file paths.
- Plex completion remains **unknown**; Quven completion is only confirmed when the source explicitly marks it.
- `totalSourceEvents` is the underlying source event count, **not** the number matching filters. `matchedEventsInScannedPages` only counts matches from scanned pages.
- A zero-match result never proves a media title unwatched or absent. A response may be interrupted or incomplete. Continue from `nextPage` if returned.
- Dates are evaluated against the YYYY-MM-DD portion of the source timestamp **as returned**. Do not treat timestamps with arbitrary offsets as a normalized UTC instant until confirmed at the source adapter.
- Cross-source deduplication is not yet available; `resultsMayRepeatAcrossSources` is explicitly true.
- Genre and language filters require verified catalogue joins. Do not infer either from free-text titles.

## Regression checklist

- Invalid dates, unknown arguments, reversed ranges and requests above four pages rejected.
- Unknown viewing timestamps omitted when a date filter is active.
- Private viewer fields never included.
- Partial results preserved when later pages time out.
- Historical reads never initiate downloads, edits, restarts or settings changes.

## Verified catalogue enrichment

An optional `enrich` flag or requested `genre` filter loads only catalogues needed by positive external IDs, after reading playback pages, within the same 12-second request deadline. Unrequested enrichment does not attach catalogue fields. Current Radarr file metadata is explicitly not evidence of the file or audio track used during playback. Enrichment uses only a unique, positive TMDb ID for a Quven movie event, or a unique TVDb series ID for a Quven episode event. If an ID is absent, duplicated, or a catalogue is unavailable, the result stays unknown/unavailable; no title guessing. Plex may provide whitelisted external GUIDs in a history response. Genre matching requires an exact catalogue genre and is not inferred from titles. `catalogueSourcesAvailable` indicates which inventory calls succeeded, rather than claiming that a specific event was found.

Plex history now requests and projects only whitelisted external GUIDs from events when provided by Plex. A unique catalogue match can use TMDb/TVDb/IMDb GUIDs, without title guessing. If Plex omits GUIDs or a match is ambiguous, identity remains unknown. No extra per-history-event Plex request is made.

**Strict identity rule:** when an event supplies multiple supported external IDs, all of them must agree with the same unique catalogue entry; conflicting or absent catalogue IDs leave the match unknown. Matching does not establish historical file identity or personal viewing.
