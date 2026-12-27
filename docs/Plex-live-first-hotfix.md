# Plex live-first hotfix

The administrator configures their Plex server and token once. In
Settings > J.A.R.V.I.S. > Personal profiles, select the Plex account
that represents the administrator, then save. Do not infer identity
from a display name. Owner flags require the verified owner token
and owner account selection; other accounts retain history access
where supported, not owner flags.

Use `vision_plex_live_catalogue` with the libraries scope for server
info, section discovery, collections, title search, counts, recently
added, exact metadata and children. Follow nextOffset using unchanged
arguments; at most 100 provider items per call. Counts are provider
reports, not atomic snapshots. Exact metadata includes credits,
genres, collections, media codecs and streams when present. No raw
paths, tokens, arbitrary URLs or provider methods.

Use `vision_plex_watch_status` with personal_history for owner video
flags. Supply section and ratingKey for an exact live movie, series,
season or episode read. For series and seasons, explicit consistent
episode counts distinguish watched, unwatched and partiallyWatched;
missing or contradictory counts remain unknown. These are provider
flags, not proof of completed playback. For movie lists only, supply
section and liveFilter watched/unwatched/all with optional exact
metadata filters. Omitting liveFilter lists explicit counts; missing counts
remain unknown. The old generation argument is invalid; old local
watch index/schedule/snapshot admin routes return 410. Old files
remain inert for rollback; no automated deletion on upgrade.

Global Playback and Personal History retain their independent
historical purpose and schedules. Global Playback controls are now
collapsed in Plex integration settings, not the Plex statistics page.
No new cache or scan is required for catalogue queries. Existing
`vision_playback` remains aggregate only, with no viewer identities.
No additional access to other profiles, private playlists, Plex
administration or arbitrary endpoints is granted. Provider compatibility
and privacy acceptance must be verified for each intended deployment.
Quven and Jellyfin behavior is unchanged.

## Exact movie collections

Resolve homonyms with vision_plex_live_catalogue collections and details.
Use vision_plex_watch_status with section and collectionRatingKey, then repeat
with offset from nextOffset. Never scan inventory or infer membership from tags.
The exact metadata parent and its /children endpoint establish membership.
Collection rows need section evidence. Natural children can inherit the verified
parent section with a matching row or container parent ID. Contradictions fail.

Each call reads up to two pages of 50 after eight owner and server checks and
one parent read. providerRequests counts these successful-path requests.
observed, known, watched, unwatched and unknown describe this call only.
Missing viewCount stays unknown. If needed, use section and ratingKey for a
specific unknown item. No automatic per-item fan-out. membersComplete requires
offset zero and a reconciled total. flagsComplete additionally requires no unknowns.
Across calls check totals and repeated IDs. There is no atomic snapshot.
Owner verification applies only to these live reads, independent of history.

## Native Intelligence

Use seriesInventory with a TV section, optional offset and up to eight genres.
Local OR matching preserves original tags and normalizes case, Isekaï/Isekai
and Fantastique/Fantasy. Follow nextOffset even without a match. Missing tags
are unknown. Use parentRatingKey to walk verified seasons and episodes.
Do not identify a next episode through gaps, specials, duplicates or unknown
flags. A local list cannot prove broadcast completeness. detailsBatch accepts
up to ten distinct ratingKeys in one section. No flags in the catalogue.

statusEvidence distinguishes explicit viewCount, consistent leafCounts and
insufficient evidence. A client default of zero is not a PMS guarantee.
No unverified children filter, full-library fallback or title inference.
Null Metadata is accepted for size zero with an exact zero childCount only.
Check sectionMismatch, offsetMismatch and memberCountMismatch independently.
An exact owner item costs nine successful requests including identity checks.

Grouped history exposes plexObservedGenres separately from catalogue genres.
plexGenreRows counts Plex rows with tag arrays, including empty arrays.
Historical evidence is not a current inventory. Animation classification
requires an explicit Anime tag and sole Japanese country of origin. Unknown
covers missing evidence and coproduction. No audio or title heuristics.
PQ and HLG describe transfer only. Explicit Dolby Vision evidence is separate.
HDR10 and HDR10+ remain unknown without dedicated proof. Part sizes are
logical only. No path, physical file fingerprint or deduplication claim.

## Infinity Polish (2.1.1)

The default series inventory still returns at most 100 current flags per
call; genre matches are scoped to inventory tags, which may omit exact
metadata. For explicit exact-genre inventory, add genreDetails=true to
seriesInventory, with the same optional genres and offset. This reads up
to two pages of ten and one fixed multi-ID detail request per page, with
no automatic full-library fan-out, persistent index or history inference.
Keep inventoryGenres separate from exact metadata genres and follow
nextOffset. A failed detail batch fails the call, never silently falls
back to inventory tags. Compare per-call coverage; absence is not proof
of definitive genre exclusion. Prefer targeted detailsBatch when only a
few candidate IDs need inspection. Genre aliases may coexist in the
same request, with up to eight distinct strings; exact duplicates remain
invalid. Season index describes the season itself; episode parentIndex
identifies its season. Specials can have index zero.

Animation evidence distinguishes explicit anime with sole Japanese
origin, Animation-tagged Japanese animation and Animation-tagged
non-Japanese animation. Manga or country alone does not establish anime;
unknown and coproductions remain unknown. Memory supportedGenres lists
available choices, not saved preferences. No migration of personal choices.
A zero child count and reconciled empty children response can establish
emptyMembersVerified; conflicting counts stay unavailable with redacted
memberCountEvidence. Missing viewCount, HDR10/HDR10+ and physical file
identity remain unproven; do not invent zero, read files or add an index.
