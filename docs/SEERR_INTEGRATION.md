# Seerr integration — historical 0.7.1 baseline and 1.7.5 paging

## Historical scope (0.7.1)
Reuse the existing Service metadata, encrypted integration settings, ArrClient, protected router, native ES modules and Smart Refresh. Add a Demandes page for movie and TV search, details, request listing and explicitly confirmed request creation only. No approval, refusal, deletion, media modification or advanced profile editing routes. Vision must work independently of AI. Future Jarvis conversational identification must present the exact media and obtain explicit confirmation before using the same request creation backend.

## Safety
- Use fixed upstream paths and typed parameters; never accept arbitrary upstream URLs from the browser.
- Probe an authenticated endpoint, not only public status. Verify the installed API version and response contracts against official documentation and fixtures before implementing writes.
- Project only necessary response fields; never expose API keys, raw upstream bodies or private user data.
- Identify media by type and TMDb ID, and requests by native request ID. Distinguish standard and 4K availability. TV requests must target the complete series only; no individual season selection or partial-series requests in Vision or Jarvis. Reject partial availability or existing requests conservatively rather than requesting a subset. Verify the upstream full-series request contract before enabling writes.
- Unknown or incomplete availability blocks mutations. Re-read current upstream state before each mutation and serialize conflicting local actions. Never automatically retry a mutation after an ambiguous transport failure.
- Confirm every mutation explicitly, including the possibility that Seerr auto-approves a newly submitted request and triggers downstream ARR searches/downloads under external configuration. No automatic actions by ArrManager.
- Verify the authenticated Seerr account and supported request attribution contract before enabling creation. Never accept an arbitrary requester identity from the browser or silently attribute a request to another account.
- Smart Refresh performs reads only; clear stale data on logout or configuration changes.
- Preserve Cosmic Dark assets, cache revalidation and existing routes.

## Acceptance
Test authentication, origin protection, SSRF, invalid identifiers, missing fields, duplicate requests, stale confirmations, upstream errors and concurrent submissions with mock services. Verify frontend navigation, safe poster rendering and session invalidation. Real server compatibility and permissions require a separate recipe. No merge or publication without explicit approval and green CI on the exact SHA.

Official API reference: https://docs.seerr.dev/api/seerr-api/

Lidarr is outside this release.

## 1.7.5 search paging contract

The historical full-series-only restriction above does not describe current administrator season selection or typed delegation. See the [confirmation contract](Operational-confirmation-contract.md) for current request authorization.

Search sends the original trimmed query with percent-encoded spaces, accents and reserved
characters. It defaults to page 1 and accepts pages 1–500. Responses keep page, totalPages
and results; pageOutOfRange identifies an empty page beyond the declared range. A zero-page
empty first response is valid. Contradictory nonempty out-of-range responses are rejected.
Optional totalResults is the provider's unfiltered count, not the number of matching movie
or TV candidates; missing, malformed or contradictory counts are null. Never estimate from
page count alone. Existing clients can ignore these additive fields.

Gateway vision_search_media requires libraries and requests, explicit mediaType,
searchSeerr=true and offset=0. It only falls back after confirmed empty local search or
subtitle-only hints. Follow nextPage as seerrPage with the same query, even when filtered
matches are empty. firstPageOnly and singlePageOnly describe just the requested page;
snapshotStable=false and absenceProven=false remain unchanged. hasMore can remain true at
the configured bound, where pageLimitReached is true and nextPage is null. Resolve exact
media type and TMDB identity; search is read-only and never authorizes a request. The
separate typed confirmation and fresh provider validation remain mandatory for delegation.
