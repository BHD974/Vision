# Sentinel and NAS capacity

Sentinel reports bounded observations from configured services, not
complete infrastructure health or automatic remediation. A dated provider
identity, version or capacity observation does not establish a vulnerability,
external exposure, RAID health or availability of other services.

Configure NAS connections in Settings → Integrations independently of
download clients. Use dedicated minimum-access accounts and review the
test result before saving. See [the setup and rollback guide](Infinity-2.1-upgrade.md)
and [TrueNAS transport](Connector-live-first.md).

| Adapter | Evidence |
| --- | --- |
| Synology DSM File Station | Per-share volume figures; never sum shares as physical capacity |
| Unraid | Fixed read-only GraphQL array capacity; source KiB preserved |
| TrueNAS 25.10 | Fixed authenticated WSS pool query; free/total bytes per pool |

No filesystem or media access, SMART/RAID health claim, arbitrary GraphQL,
or NAS write. Other platforms are not claimed supported. Actual appliance
version and access rights require local verification.

Enable monitoring separately per source, then verify the next reading
with the browser closed. Source consent is bound to the saved connection;
rotation requires review. Alerts are separate and initially disabled,
with a default 10% free threshold. Gotify delivery is not proof of recovery.
Missing, stale, contradictory or failed observations remain unknown.

For applicable guarded service probes, successful HTTP is evidence of
cleartext credential transport on that hop. It is not proof of public
exposure. HTTPS certificate expiry is based only on the validated peer
leaf's notAfter when available; the warning window is 30 days. Missing
or failed TLS evidence stays unknown; certificate verification is never
disabled. Alerts use the opted-in scheduler and incident deduplication.
No automatic correction, host change or credential disclosure.
