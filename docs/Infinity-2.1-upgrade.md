# Vision 2.1.0 — Infinity upgrade and rollback

This guide covers the 2.1.x Infinity releases, including 2.1.1. Confirm the image digest and the version
reported by the running instance before collecting acceptance results.
Never assume that a floating tag contains this candidate.

## Before replacing an instance

1. Preserve the running image digest and a consistent copy of the complete
   configuration while writes are stopped. Keep the existing deployment
   secret securely and separately. Verify restoration on an isolated copy.
2. Review pending approvals and reconcile uncertain operations against
   provider receipts. Do not retry a grab, restart or request on upgrade.
3. Keep configuration ownership and deployment keys unchanged. Do not
   mount media directories. Start with a disposable copy and authorized
   synthetic endpoints. Prevent copied monitoring plans and notifications
   from reaching production during testing.
4. Review the configuration migration and historical release notes
   before upgrading from an earlier version. Preserve a matching
   configuration backup for rollback.

## Current Plex status and historical collection

Select the administrator's Plex owner account in Settings → J.A.R.V.I.S.
→ Personal profiles. Use live catalogue and owner-status reads for current
questions. Exact collection, series inventory, season and episode reads
need no manual index. A missing count is unknown; filtered membership
does not establish manual origin or completed playback. The former
current-status index is retired; existing files remain inert for rollback.
See [Plex live-read contracts](Plex-live-first-hotfix.md).
Global Playback and Personal History keep distinct indices. Verify initial
progress, interrupted collection, restart and incremental refresh without
a browser. Keep old data until an isolated rollback test succeeds.

## NAS settings

In Settings → Integrations use dedicated read-only accounts. A successful
test must return capacity. Enter the secret again to save it. A saved
configuration alone does not establish current connectivity.

| Source | Required access | Measurement |
|---|---|---|
| Synology DSM | File Station share listing, independent of Download Station | Per-share volume figures, never summed |
| Unraid | GraphQL array capacity | Array free and total KiB |
| TrueNAS 25.10 | HTTPS origin, username and dedicated API key with POOL_READ | Free and total bytes per pool |

TrueNAS requires a certificate matching an allowed private hostname or IP.
Mount the issuing CA as a single DER certificate at
`/run/secrets/truenas-ca.der` read-only. Keep hostname validation on.
See the [connector limits](Connector-live-first.md) for the fixed WSS
path, size limits and authentication contract. Verify compatibility on
the target version before relying on alerts.

Enable monitoring separately per source, then verify the next reading
with the browser closed. A new encrypted connection requires renewed
consent. Alerting is separate, initially off, with a default 10% free
threshold. Gotify delivery and Sentinel must also be enabled. Missing or
stale data cannot prove recovery. These measurements do not certify
physical drive or RAID health.

Recovery keeps the DSM/Unraid selection separate from TrueNAS credentials.
The deployment secret and trust certificate require separate handling.
Do not assume that restoration of credentials enables a schedule. Review
all source selections before enabling external access.

## Rollback

Stop the candidate and preserve its evidence separately. Restore the
previous digest, matching pre-upgrade configuration, deployment secret
and permissions as a set. Do not point an older build at newer schedules,
indexes or Recovery archives. Check authentication and provider identities
before resuming collection. Reconcile operations since the backup against
provider records and retain uncertain receipts without replay.

See the [acceptance procedure](Infinity-2.1-acceptance.md) for coverage
and unresolved real-provider validation.
