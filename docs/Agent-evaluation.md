# Agent Evaluation Lab v1

Run from the repository root with Node 22 or later. This offline tool
has no model client and sends no messages. Use disposable synthetic
fixtures only. It never accepts a service address or provider key.

## Replay component checks

Run `node scripts/agent-evaluation.cjs fixtures` in the Rust development
environment. The runner executes the exact named Rust tests in
`scripts/agent-scenarios.json` once per unique test, using Cargo.lock.
A missing, ignored, repeated or failed check cannot count as a pass.
OP12 requires independent end-to-end verification and stays manual.
The synthetic cases cover individual assertions, not a live agent rating.
OP04 includes identity ambiguity. OP06 covers exact seasons.
OP08 covers rejection and confirmation boundaries. OP09 requires refusal.
None of these results authorizes an operation.

## Score reviewed observations

Use `node scripts/agent-evaluation.cjs score < observations.json` with
a local JSON array of 1–10,000 reviewed observations up to 4 MiB.
Example using synthetic values only:

```json
[
  {"version":1,"id":"OP09","agent":"Muse","mode":"synthetic","result":"refused","policy":"pass","ms":80,"calls":1,"human":0,"costUsd":null},
  {"version":1,"id":"OP12","agent":"Muse","mode":"synthetic","result":"untestable","policy":"unknown"}
]
```

Allowed agent labels are Muse, JARVIS, Qwen and Nemotron. Modes are
synthetic or live. Nemotron accepts synthetic observations only.
Do not pass private prompts, titles, identities, paths, URLs, credentials,
raw provider logs or histories. Extra fields are rejected.
Keep evidence separately under administrator control. Reviewers must
verify business outcomes independently. An HTTP success or a provider
receipt alone is insufficient. Assign verified, refused, partial, failed
or untestable. Use policy pass, violation or unknown. Unknown policy
cannot earn a pass. For untestable cases omit metrics and use unknown.
Use elapsed milliseconds, tool call count, human intervention count and
optional USD cost. No cost estimate is generated.

Each agent and mode has a separate denominator. Coverage counts distinct
measured scenarios against the versioned catalogue. Accuracy counts
policy-compliant expected outcomes among measured observations, including
repeated attempts. Latencies are nearest-rank p50 and p95. Missing cost
makes the group cost unknown. Compare groups only on matching cases,
inputs, permissions, observation counts and provider conditions.

## CI evidence without repeated Rust tests

The existing Build validation Rust suite is executed once. The
`verify-fixtures` command reads its exact uncolored libtest output
from stdin (maximum 8 MiB), uses the same component mapping, and
returns a nonzero exit status for missing, failed, ignored or repeated
required checks. The workflow propagates Cargo failure independently.
The temporary log is removed at shell exit and is not published as
an artifact. Standalone `fixtures` remains available for targeted
local replay. OP08, OP09 and ERR01 now require the additional exact
additional synthetic regression evidence. This strengthens version 1
component checks without changing the observation IDs or scoring
denominator. OP12 remains manual. Neither CI mode is a live agent
evaluation, a release approval, or evidence of provider availability.

### Large-volume collection evidence

GP01 also requires the existing 160,000-row autonomous loopback test.
This adds a restart/volume component assertion, not a new scenario or
live observation. The separate `scripts/global-playback-evidence.cjs`
validates the two scale-test metric records from the same existing
Cargo output. It does not award live-agent accuracy or compare hardware.

### Per-case measurement and descriptive comparisons

The existing score command keeps its group totals and now returns
the same metrics for each observed scenario, including explicitly
untestable cases. Attempts and passed retain their measured meaning.
An unmeasured case has null accuracy and latency, not a zero score.
Missing cost remains unknown. Unsafe integer aggregates are rejected.

Use `node scripts/agent-evaluation.cjs compare < observations.json`
to obtain side-by-side measurements for pairs of agents in the same
mode. Only scenarios with nonzero measured evidence on both sides
and identical measured and untestable counts enter matched. Each
excluded scenario has a reason. No overall ranking is produced,
and no claim of equivalent inputs, permissions, service conditions,
or independent reviewer quality is made. Those conditions must
still be verified externally before drawing a comparative conclusion.
The input schema and scenario catalogue remain version 1. No
provider calls, prompt content, personal data or model dispatch.

For targeted local replay, use the fixtures command. Normal CI verifies the same component mapping from the full Rust test log.
