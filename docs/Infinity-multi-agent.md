# Infinity — Multi-Agent Intelligence

Vision provides optional administrator-configured Ollama and NVIDIA NIM
advisory adapters. It is not a general-purpose autonomous model router.
A private network origin alone is not proof of local-only inference.

Configure up to four local model/origin pairs with unique IDs. NVIDIA uses
the fixed HTTPS endpoint https://integrate.api.nvidia.com/v1/chat/completions
with a separately encrypted provider key. No arbitrary remote endpoint,
redirect, proxy or cloud fallback. Only the exact existing NVIDIA
ID, adapter, origin and model can retain a stored key when omitted.
Changing the destination requires a new key. Empty keys are invalid;
removing the entry or changing adapter drops the credential.
Keys are never returned. Configuration changes require the reviewed
registry revision. Stale administrator inference revisions are refused.

## Public-only advisory

Only the closed server-owned topic catalogue is supported: AV1 compatibility
and media metadata. No arbitrary prompts or caller-provided classifications,
personal history, explicit memory, infrastructure topology, secrets or
raw logs are sent. Unclassified or private data is ineligible. A provider's
own authentication secret is used only for authentication to that provider.
Never route private context to a public provider.

The administrator explicitly opts models into eligible topics. A confirmed
single-model or two-model comparison uses only eligible configured models.
Both advisers receive the same public topic, never prior replies or private
context. Results are unverified, non-executable advice. No automatic
degradation or fallback. Probes and advisory requests are bounded and
respect cooldowns and revocation. No automatic retry of uncertain work.

For delegated requests, grant mcp and public_advisory and separately enable
delegated advisory on each eligible model. The closed tool arguments do
not accept arbitrary text, context or a caller-selected provider. The
originating grant is rechecked before and after each call. Explicit
assistant-attested consent is not independently verified human consent.
Use the actual tool schema for request identity and consent fields.
Delegation cannot grant new rights, execute tools or approve proposals.

Live provider credentials, runtime compatibility and client consent must
be checked independently. The offline Agent Evaluation Lab sends no
requests. See [the Gateway contract](JARVIS_GATEWAY.md).
