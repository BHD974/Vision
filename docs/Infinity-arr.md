# ARR delegated recovery

A release confirmation replaces its signed challenge with a signed, non-executable
marker in the same atomic JSON write. It retains the original ID, typed intent,
origin, times and credential-bound installation digest. It drops provider evidence.
Only the in-flight call holds the original proof. No restart worker or retry.

- The original 300-second permission interval never extends. Marker retention
  lasts 24 hours from preparation, checked on lookup and pruned on updates.
  At 256 retained markers new grabs fail closed without consuming the challenge.
  Pending confirmation limits remain separate. Back up state before upgrade.
  Old binaries cannot parse the new evidence variant. Drain active requests
  and reconcile receipts before rollback. Never restore reusable old challenges.
- Read status with the original credential, unchanged installation and current
  MCP, library, grab and, if used, override permissions. The approval journal
  is authoritative after reservation. A marker alone reports accepted without
  dispatch evidence, including after interruption. It is not proof of submission
  or a running worker. Refused means the call stopped before durable reservation.
- The eight-second budget covers binding check, validation, reservation, POST
  and observation. It excludes local acceptance and final marker storage.
  Cancellation after reservation is uncertain even if the provider shows no
  queue entry. Inspect status and reconcile with the administrator. Never retry
  automatically. A submit receipt is not evidence of download or import.
- Simulated failures do not identify the cause of the historical 502. Prowlarr
  discovery stays informational. No new dispatch or manual action path.

## Diagnostics and acceptance

Successful preparation logs only its opaque ID and duration. Confirmation
logs reservation, expiration of the time budget and elapsed milliseconds.
Completed target, release, revalidation/reservation, POST and readback phases
use the same operation span. A missing phase is not proof of no delivery.
Status nextStep guides reconciliation without automatic execution.

Reproduce with cargo test --locked approval or filter by individual test name:
interrupted_before_dispatch_retains_status, lost_provider_receipt_never_replays,
provider_deadlines_preserve_the_dispatch_boundary and
expired_release_cannot_enter_dispatch_and_marker_cannot_be_reused.
After an authorized deployment retest the two providers separately, selecting
and explicitly confirming each exact release. Capture safe durations and
status evidence. Stop on uncertainty. Do not retry an uncertain submission.
