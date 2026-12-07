# Vision Context Engine — 0.8.2 development contract

The scoped, opt-in Gateway adds `GET /api/gateway/v1/context?detail=summary|detailed` (new `context` permission). The endpoint is read-only and cannot approve, queue, download, delete or modify anything.

The summary returns authorized integration configuration, predictive signals, objectives, aggregate libraries (including Lidarr artist counts), downloads, playback, Tdarr and logical storage. Each section requires its corresponding read scope in addition to context. A context-only key returns empty sections, findings and recommendations; scopeRestricted distinguishes omitted permissions from missing data. Detailed also includes a bounded, allowlisted projection of Intelligence Core findings (kind, severity, confidence, availability, code), excluding identifiers and arbitrary upstream fields. Existing projections are reused; some catalog reads may overlap. Each collection has a 12-second timeout; all authorized collections run concurrently. The response declares `generatedAt`, `source`, `availability`, `assembledAt` and `confidence`. `assembledAt` indicates when the **Gateway response was generated**, not when an upstream observation originated; freshness must still be established by the original predictive signal's `coverage`.

Recommendations are observational review prompts, not forecasts or commands. Only evidence with adequate coverage produces pressure recommendations. A growing logical media inventory is not proof of decreasing physical NAS free capacity. Missing data must never become zero or "healthy".

The context scope is independent of every other Gateway scope. It must not allow access to the full `/libraries`, `/activity`, `/playback` or `/requests` endpoints. No full media paths, service URLs, credentials, torrents, user or device identities, or secrets are returned.

## Manual acceptance

Confirm that a key with only `status` receives HTTP 403 for `/context`; a key with only `context` gets an empty context and still receives HTTP 403 for `/libraries`. Check invalid or revoked credentials, restart persistence, unavailable integrations, source-specific stale/insufficient history, and no active actions. Confirm both `summary` and `detailed` and that the latter never leaks raw credentials.
