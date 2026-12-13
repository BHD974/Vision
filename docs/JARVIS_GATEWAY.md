# J.A.R.V.I.S. Gateway — Vision 1.5.1

The Gateway exposes versioned read endpoints and proposal submission to independent assistants (Windows, Linux, local or hosted). It is **disabled by default** and runs no model, chatbot, agent, or autonomous workflow. No paid token billing is needed by ArrManager. An external assistant may have its own costs or connectivity requirements.

## Setup

As an authenticated administrator, open **Paramètres → Options → J.A.R.V.I.S. Gateway**, enable the Gateway, and generate an independently revocable key. Give the key only the scopes required by the assistant. The plaintext is displayed once and can be dismissed or is removed on logout; ArrManager persists a SHA-256 digest rather than the plaintext. Revoke a key or disable the Gateway to immediately deny subsequent requests.

Use the HTTP header **Authorization: Bearer agw_…**. Neither an administrator session cookie nor ARR_MANAGER_ACCESS_TOKEN authenticates to Gateway endpoints. Serve the app behind your existing HTTPS reverse proxy if you access it over a network. Keep the key out of URLs, logs, screenshots and untrusted clients.

An example, with a locally held secret:

~~~sh
curl -H "Authorization: Bearer $ARR_GATEWAY_KEY" \
  https://your-arrmanager-host/api/gateway/v1/capabilities
~~~

## MCP connection

Enable both Gateway and MCP, grant the `mcp` scope and the scopes needed by each tool. Send HTTP POST JSON-RPC 2.0 requests to `/api/gateway/v1/mcp` with `Authorization: Bearer <key>` and `Content-Type: application/json`. Native clients must omit Origin. Protocol version: `2025-03-26`. Initialize, send `notifications/initialized`, discover permitted tools using `tools/list`, and invoke them using `tools/call` with `name` and `arguments`. The catalogue contains 42 tools; discovery is filtered by granted scopes. Assistants cannot approve or execute proposals. See [Human Approval Center](HUMAN_APPROVAL_MCP.md) for separate human confirmation. Client interoperability remains to be validated.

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

The preview request is JSON with "kind" (film_add, seerr_request, quality_review, storage_review) and "title" (1–180 characters). The response contains a proposal, "executionAllowed": false, and "requiresHumanApproval": true. No Gateway execute route exists. POST /api/gateway/v1/actions/propose submits a review request with the propose scope.

Read responses do not silently substitute zero for unavailable sources. Every remote read is time-bounded and preserves service availability. Libraries return an explicit 50-item sample limit. The global download availability is confirmed only when both configured queue sources respond successfully; a partial result retains the individual source availability. Use MCP tools for targeted library search, playback history, collection audits and integration health. Coverage depends on the connected sources. Future additions must use bounded, source-specific projections with their own scopes.

All authenticated administrative responses carry Cache-Control: no-store; keep key creation responses out of proxy/browser caches. The key display is removed when navigating away from Options or when the session is lost.

The administrative routes /api/settings/gateway, /api/settings/gateway/keys, /api/settings/gateway/keys/:id and /api/settings/gateway/activity remain protected by the existing administrator session and origin controls. A key can access only its granted scopes. Up to 16 active keys are allowed; active keys are limited to 60 requests per 60-second window in a single process. Recent activity retains up to 50 entries **in memory only** and contains key IDs and scopes, not credentials or IP addresses. Restarting clears these diagnostics and rate windows. An authenticated administrator can revoke a key without restarting.

Configuration persists under ARR_MANAGER_CONFIG_DIR/gateway.json (normally /config/gateway.json), using restrictive atomic writes. Corrupt configuration fails startup closed. Secure the persistent volume and your reverse proxy. Do not expose raw integration credentials, upstream URLs, NAS or media paths, torrent identifiers, or downloads to an assistant.

## Validation checklist

Check default-disabled/unauthenticated behavior, administrator management, key scope rejection, revoked key rejection, preview non-execution, and JSON persistence after a Docker update. Also verify the Theme Studio fix: pure-black top bar and sidebar, sidebar image pinned to the bottom of the viewport when scrolling, Vision banner dark overlay, and no separate cosmic character selector.

## Gateway context (0.8.2 development)

See [context contract](GATEWAY_CONTEXT_0.8.2.md). Context is an independent opt-in scope, and detailed findings use a strict allowlist excluding source-local IDs; no Gateway execution or approval endpoint exists.
