# OpenUltron client assessment — Vision 1.7.5 candidate

Assessment: 2026-12-16. External project: https://github.com/codeWithNitish01/OpenUltron (public, Apache-2.0; evaluated `main`).

## Facts verified from source

- OpenUltron is a derivative of OpenJarvis, not an upstream rename or replacement.
- NVIDIA Nemotron via OmniRoute is supported; optional OpenRouter and Ollama fallback. Free cloud quotas and provider availability are variable. The NVIDIA key is for model inference, **not** Vision authorization.
- `docs/user-guide/mcp-external-servers.md` documents external MCP discovery: initialize, initialized, tools/list, tools/call, Streamable HTTP and stdio, bearer `token`, per-server include/exclude filters, and agent tool registration. It explicitly applies to tool-using OpenJarvis agents such as `native_react` or `orchestrator`.
- `src/ultron/server/ultron_brain.py` powers the standalone voice/chat assistant and currently enumerates local static tool modules. Its `_run_tool_raw` dispatch does not discover external MCP tools; thus voice/HUD Vision access is **not demonstrated**, even though the framework's agent client has external MCP support.
- The standalone assistant holds selected PC actions in conversation memory and accepts a subsequent yes/no. This is a local client-side gate, not independent proof of human authorization to Vision.
- `docs/deployment/docker.md` covers the framework API server; Windows desktop orb functionality is separate. A Docker deployment must not be interpreted as a verified, complete voice-orb deployment.
- External MCP bearer token is a dedicated Vision Gateway key with read-only scopes initially, never an NVIDIA key or a copied administrator session token.

## Expected interoperability and constraints

1. Configure a new separately revocable Vision key with **read-only, least-privilege** scopes and no execution scopes.
2. On a private test host, configure the OpenJarvis agent's `[tools.mcp]` with the Vision Streamable HTTP endpoint and a dedicated bearer token kept in local protected config. Do not copy real URLs, tokens or local paths into repository artifacts.
3. Confirm `initialize` protocolVersion negotiation, `notifications/initialized`, `tools/list` and `tools/call`, including supported error handling, session-id persistence, language, and complete pagination.
4. Distinguish tool-using agent CLI success from **Ultron voice/HUD** success; the latter needs explicit MCP-tool bridging and regression tests, unless newer upstream behavior demonstrates otherwise.
5. Verify the spoken confirmation path after losing a session/restart, forged assistant text, replayed approval, changed target, revoked key, simultaneous requests and an unavailable provider. Voice recognition is *not* equivalent to a Vision-authorized human signature.
6. No new execution scopes, automatic trust, client-based privilege elevation or real downloads before the authorization architecture is approved and tested.
7. Test availability of NVIDIA Nemotron/OpenRouter tool/function calls independently of Vision's MCP protocol compatibility. Some providers may return text-encoded tool calls.

## Operational acceptance tests (generic fixtures)

- Read-only catalog search and RDT/Download Station progress: results report source, phase, bytes, speed, ETA when available, unknowns and evidence; no task mutation.
- Client with no access: `tools/list` hides forbidden tools; direct forbidden call is rejected.
- Expired/revoked key: access denied; an in-flight call must not gain permissions.
- Vision unreachable: clear error and no invented successful task status.
- Without an explicit action grant and exact preauthorized non-critical target, a restart request can only use the human-review path. With delegation, prepare the exact target and require fresh consent before confirmation; use only isolated fixtures for acceptance.
- Voice "yes" after preview is not sufficient by itself. A trusted assistant must use the exact prepared intent, unexpired challenge, current grant and explicit attestation; do not treat speech recognition as independent server proof.

## Refreshing an assistant session

Reconnect after upgrading Vision. Re-read initialize instructions and tools/list with the active key. When context is granted, call vision_get_instructions. Check saved client prompts and administrator preferences for older approval rules. Preserve intentional restrictions and ask the administrator to resolve conflicts. A prompt never grants a scope.

For a delegated container action, read delegationPreflight and verify the action-specific scope. A denial in restartPreflight concerns the proposal workflow only. For release_grab, distinguish a normal selection from an eligible score exception and present the replacement risk before asking. See the [confirmation contract](Operational-confirmation-contract.md).

## Recommended setup

OpenUltron is the recommended assistant to evaluate. Start with the agent
framework and a separate key limited to mcp and status. Follow the
[administrator checks](Operational-acceptance.md) before enabling delegation.
Vision supports the [hybrid contract](Operational-confirmation-contract.md).
An explicit spoken or typed selection can be attested by a trusted assistant
with the matching grant. Voice/HUD integration still requires a real test.
On reconnection, recover the original attempt status. Never interpret a new
conversation or an expired challenge as permission to repeat a command.

For 1.7.5, inspect riskLevel and networkRisk before Portainer consent; reinforced grants
are administrator-only and distinct from proposals. Read personal genre coverage and Plex
query coverage before reporting absence. Follow Seerr nextPage with the same query; stop
on persistent scan errors or lack of progress. Client interoperability remains unverified.
