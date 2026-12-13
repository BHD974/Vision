# Vision 1.5.0 — external review acceptance checklist

Source: Domenico's 2026-12-08 static review of public Vision 1.4.0, commit 6111ad5. Findings must be reproduced against private development code; unchecked items are not confirmed fixes.

## Phase 1 — Gateway / OpenJarvis
- [x] B5 (partial): per-origin pending proposal quota (40), global capacity unchanged, expiry and isolation unit test. Revocation and full lifecycle integration still to verify; no execution permitted.
- [ ] D5: extract shared read services when touching Gateway handlers; no broad rewrite.

## Phase 2 — Performance and reliability
- [ ] A1: named operation-specific timeouts; same search/reverification budget; ambiguous POST outcome must not encourage duplicate grabs; verify proxy limits.
- [~] A2: qBittorrent `SID` / `QBT_SID` extraction and nonempty-cookie rejection covered by `src/integrations/downloads/qbittorrent.rs::session_cookie_accepts_legacy_and_new_names`. Authentication fixtures for rejected credentials and a real isolated 5.2 instance remain pending.
- [~] A3: Gotify ARR ledger regression tests in `src/integrations/gotify/poller/arr_delivery_tests.rs` cover confirmed delivery across restart, ambiguous receipts, interrupted sends, and no blind retry. Live end-to-end notification delivery and restart checks remain pending.
- [~] A4: `src/integrations/portainer_alerts.rs::alert_obeys_grace_period_and_is_sent_once_per_incident` exercises the 120-second minimum grace period, duplicate suppression, recovery, and a temporarily unreachable environment. Real Portainer/Gotify integration acceptance remains pending.
- [ ] A5: reset filters, session transient failures, HTTP errors before JSON, bounded season search concurrency.
- [ ] C: remove test-only dead production paths after checking references; unify Dolby Vision recognition and scope contracts; assess remaining legacy items.
- [ ] D: targeted shared HTTP/read/settings logic where necessary; defer broad module/state/layout rewrites unless needed for correctness.

## Phase 3 — Security and delivery
- [ ] B1: bounded response parsing on grab/specials paths.
- [ ] B2: measure movieId coverage and decide fail-closed policy without unsafe grabs.
- [ ] B3/B4: fail closed on unreadable Deezer settings; sanitized Quven MCP startup diagnostics.
- [~] B6/B7/B8: service-specific errors and IPv6 literal validation require further review; Jellyfin now uses the compiled `CARGO_PKG_VERSION` instead of a hardcoded `1.3.0` authorization version, with a regression test in `src/integrations/jellyfin/version_tests.rs`. Real Jellyfin compatibility remains to be verified.
- [ ] E: verify private CI, immutable version/SHA tags and validated image promotion; pin build dependencies where practical; assess public hosted CI, license and email privacy with owner approval. Never connect private runner to public repository.
- [ ] Full regression suite, five languages, Gotify, Docker and OpenJarvis acceptance; record residual risks and deferred items.

Every fix requires a regression test that fails before the fix where practical, with exceptions documented. No real grab, deployment, merge, publication or public sync without explicit approval. Keep the approved phase order. No new dependencies or broad abstractions without demonstrated need.

## Validation snapshot — 2026-12-10
- PR #113 head `ef104fa`: GitHub Actions validation #2129 completed successfully (Rust formatting, strict Clippy, Rust tests, JavaScript checks/tests). This is automated validation, **not** real upstream integration acceptance.
- Checked source for A2/A3/A4 against the current development branch; partial status means a regression test exists but real qBittorrent 5.2 / Gotify / Portainer instances were not exercised in this review.
- `docs/JARVIS_1.5.0_LIVE_VALIDATION.md` still reports all OpenJarvis and Muse cases as **Not tested**. No live voice, model orchestration, Seerr dispatch or public Docker readiness claim is justified by green CI.
- Before release: rerun CI on the final head, inspect remaining items above, perform a private owner-approved live recipe and record failures/unknown results. Do not equate test coverage with full security audit certification.
