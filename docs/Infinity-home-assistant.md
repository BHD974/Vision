# Infinity — Home Assistant

Optional administrator-only Home Assistant integration. Configure a
trusted private origin and dedicated token in the J.A.R.V.I.S. settings
panel. Connection and exact light allowlist are encrypted; credentials
are not returned. The connectivity probe and state catalogue are explicit,
bounded operations, with no automatic request on mount. The fixed state
catalogue reads the provider's /api/states and projects supported fields.
Treat missing or unavailable entity state as unknown.

## Light controls

The allowlist is empty by default and supports up to 32 exact light entity
IDs. Replacing or disabling the connection clears the allowlist. Empty
selection can revoke access without upstream availability. Save changes
against the reviewed revision; reload after a failed or canceled save.
Only exact turnOn/turnOff commands for allowlisted, available light entities
are supported. No arbitrary service, target, toggle, climate control,
automation, assistant delegation or generalized command execution.

Execution is separately enabled for the running process, defaults off and
is never restored by restarting Vision. Connection and allowlist replacement
also revoke it. Review the saved list and explicitly activate again.
Prepare the exact target and current state, confirm the proposed transition,
and recheck fresh state and authorization before a single dispatch.
Stale, canceled, expired and reused confirmations are rejected. An already
satisfied state does not require a dispatch. An uncertain result must be
observed, not retried. No provider request on component mount.

Use an isolated fixture for acceptance. Source tests exercise scope,
origin, confirmation, revocation, restart and concurrent dispatch.
Real Home Assistant compatibility, actual physical state and production
deployment remain separate administrator checks.
Reference: https://developers.home-assistant.io/docs/api/rest/
