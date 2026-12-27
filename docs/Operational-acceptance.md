# Vision — Administrator acceptance

Use a disposable instance and synthetic providers to test failure modes.
Start with a dedicated read-only assistant key. Enable Gateway and MCP,
discover the actual tool schemas, verify required scopes and denial of a
restricted key, and compare MCP and REST for the same credential.
Validate the intended running image and preserve a compatible backup.

Supported delegated operations require the exact target, fresh provider
validation, explicitly configured permission and separate human consent.
Review the [confirmation contract](Operational-confirmation-contract.md).
An assistant cannot approve its own proposal. Never replay an uncertain
dispatch. Portainer diagnostics are read-only for assistants; manual
administrator operations are separate. See [Portainer](Infinity-portainer.md).

Review source coverage, freshness, privacy and actual UI behavior before
depending on a deployment. Follow the [Infinity acceptance checklist](Infinity-2.1-acceptance.md)
and [Plex live contract](Plex-live-first-hotfix.md). Provider refusal is not
proof of absence or authorization. Verify rendering and accessibility
separately from API responses. Record only redacted evidence.
