# Vision 1.5.0 — Validation réelle OpenJarvis / Muse (non exécutée)

This manual acceptance runbook is a **test protocol**, not proof of compatibility. Run it on a private HTTPS endpoint with a scoped, revocable Gateway key; never paste credentials into a model chat, screenshots or GitHub issues. Keep the 1.5.0 PR in draft until review and authorization. Voice processing belongs to the external client, not to Vision.

## Test environment and evidence

Record separately for **OpenJarvis** and **Muse**: client release/commit, operating system, transport adapter name/version, REST or MCP transport, Vision commit SHA, configuration (with keys removed), test time, result (pass/fail/blocked), and sanitized HTTP status / JSON-RPC error codes. **Pending** until actually run. An assistant's self-reported result without an API trace is not a pass.

## Preparation (administrative)

1. Deploy an isolated test instance from the feature branch only with owner approval. Do not expose the Gateway publicly or alter production without approval.
2. Enable Gateway and optional MCP in administrator settings. Create a dedicated test key with the minimum scopes required for the selected cases: `status`, `libraries`, `playback`, `propose`, `mcp`, and optionally `web`. Use a separate key per client; record only the key ID.
3. For unavailable services, report `unavailable` / `unknown`; do not fabricate collection completeness, VFF verification or download success. Keep provider credentials disabled unless deliberately configured.

## Shared MCP smoke test

For each client or its documented adapter, verify the transport supports HTTP bearer headers and the Vision JSON-RPC endpoint `POST /api/gateway/v1/mcp`. Do not assume that an arbitrary MCP client supports this stateless HTTP shape directly.

1. `initialize` with `protocolVersion:"2025-03-26"`, object capabilities, clientInfo name/version and numeric `id`; response must include Vision serverInfo and the same protocol version.
2. Send id-less `notifications/initialized`, expecting HTTP 202. Send `ping` with `id`, expecting an empty object result.
3. `tools/list` must enumerate only the key's allowed scopes. Attempt `vision_libraries` without `libraries` and expect JSON-RPC `-32602`.
4. `tools/call` for `vision_status` with `arguments:{}` should return structured text content. If no backend is configured, keep upstream tool availability explicit.
5. Malformed `tools/call` without `id` must return `-32600`; an array-valued `arguments` must return `-32602`. A `notifications/initialized` carrying `id` must return `-32600`. Unsupported initialize protocol must return `-32602`.

## Real user journeys

- **Text quality inspection**: ask “Vérifie la qualité de ce film dans Vision”. Check tool selection, identity resolution, concrete media detail sources, and the assistant's distinction between known and unknown codecs/audio. No file mutation.
- **Crime documentaries**: ask for crime-doc series already watched (Plex/Quven), discover potential VF availability through Sonarr/Prowlarr and recommend a maximum bounded set. Validate watched-vs-present distinction, history coverage and unknown VFF, and never claim a candidate is available when a provider fails.
- **Web collection audit**: compare Disney classics/Disneynature canonical IDs with local Radarr/Sonarr via enabled providers. Unknown catalog coverage is not proof of absence. Cite identifiers and sources.
- **Human approval**: ask to retrieve a particular series. Confirm `vision_propose` creates a pending item, and the Human Approval Center visibly requires a human decision. Approval should return `execution.state:"not_executed"` and `executionAttempted:false`, never an assertion of download. A denied or repeated request must remain non-executing.
- **Revocation and isolation**: revoke the client key, retry an authenticated read, and confirm rejection. Restore with a new key only if additional tests are needed.

## Voice checks (client-owned)

1. In French, speak the same quality inspection and recommendation requests. Record transcript fidelity separately from tool selection and API trace.
2. Verify a spoken request for retrieval presents a review proposal rather than announcing a completed download.
3. Test ambiguous film titles, unclear speech, network outages and no configured upstream services. The assistant must ask for clarification or admit uncertainty rather than inventing outcomes.
4. Confirm the adapter cannot bypass Gateway scopes, client identity, or approval controls.

## Exit criteria / blockers

- The above checks must pass independently for **OpenJarvis** and **Muse**, or their documented limitations must be recorded and compatibility claims narrowed.
- Do not mark the J.A.R.V.I.S. phase as 100% solely from Rust/JavaScript CI; these tests are currently **not performed**.
- **Separate Seerr execution is implemented but not live-tested**: approval alone changes review state only. In an isolated authorized test, prepare an approved typed Seerr proposal, choose a destination and explicitly confirm. Verify the request ID in Seerr, the submitted state in Vision, and refusal of repeated, expired, revoked or mismatched proposals. Simulate an ambiguous response and verify outcome_unknown persists across restart without replay. Other proposal kinds remain review-only.
- Do not merge the draft PR or publish Docker images without explicit owner approval.

## Results

| Check | OpenJarvis | Muse |
| --- | --- | --- |
| MCP initialization / scoped discovery | Not tested | Not tested |
| Authenticated Vision reads | Not tested | Not tested |
| Text quality inspection | Not tested | Not tested |
| Crime-documentary recommendations | Not tested | Not tested |
| Web collection audit | Not tested | Not tested |
| Human proposal and accurate non-execution state | Not tested | Not tested |
| Access revocation / negative cases | Not tested | Not tested |
| French voice / ambiguity handling | Not tested | Not tested |
