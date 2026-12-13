# Vision 1.5.1 — Performance acceptance protocol (not yet measured)

This is a **repeatable manual performance test plan** for the isolated 1.5.1 deployment, **not** measured performance data. Do not copy production credentials or media histories into benchmark reports. An isolated deployment and the owner's authorization are prerequisites; no production stack is changed by this document.

## Test environment and reproducibility

Before each run, capture (without secrets): **immutable image digest**, Rust package version, Git commit SHA, browser and OS versions, host CPU/RAM, whether the browser cache is cold or warm, enabled Vision modules, configured provider names, approximate Radarr/Sonarr/Lidarr library sizes, and page navigation order. Note local vs proxied access and measured network latency; comparing different paths without these controls is misleading.

The code's page scheduler uses a **30-second default refresh cooldown** and configurable longer per-service cooldowns. A navigation to an already active page does not automatically repeat its reads. The test should distinguish frontend navigation and paint from provider-network latency; do not treat a skipped cooldown refresh as evidence of a faster upstream query.

## Measurements (five repeats each)

1. **Cold first authenticated load:** use a fresh browser session with cache disabled, authenticate, open the dashboard and measure navigation-to-useful-content and total script transfer. Record the browser Network request count, total transfer bytes, slowest resource, console errors and Long Tasks. Do not publish request URLs with tokens.
2. **Warm return to dashboard:** visit a lightweight page and return within 30 seconds; measure perceived render latency and confirm there is no duplicate burst of previously scheduled catalog requests. Then repeat after the cooldown expires to measure a genuine refresh.
3. **Heavy page navigation:** alternate `#bibliotheque`, `#series`, `#monitoring`, `#historique`, `#downloads` and `#discovery` on a configured test instance. Record time to first useful content and time to stable state for each page, with exact provider availability. Distinguish spinner time from successful data arrival.
4. **Rapid navigation:** navigate between dashboard, library and settings while reads are pending; verify stale replies do not overwrite the visible page and that the browser does not launch repeated duplicate requests. Check the console for unhandled promise rejections.
5. **Session boundary:** start a slow read, sign out, then sign in again; confirm private data disappears on logout and old responses never repaint after a new session. This tests correctness, not a pure speed metric.
6. **MCP read-only latency:** in the isolated Gateway, measure `vision_search_media`, `vision_movie_details`, `vision_watch_history` and `vision_integration_health`, using authorized least-privilege keys. Record elapsed time, catalog size, pagination and upstream health, and whether responses report incomplete coverage. Never benchmark by triggering a Seerr mutation.
7. **Resource limits:** use Docker/Portainer metrics in the isolated stack to record peak and steady-state CPU, RAM, restart count and health-check continuity during the preceding scenarios. The local browser's memory graph is separate from the server container's memory consumption.

## Reporting template

| Scenario | Cold/warm | Repeats | Median (ms) | P95 (ms) | Network requests | Transfer (KB) | Container RAM (MiB) | Result | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| First dashboard load | Cold | 0 / 5 | NON MESURÉ | NON MESURÉ | NON MESURÉ | NON MESURÉ | NON MESURÉ | NON TESTÉ | |
| Dashboard return within cooldown | Warm | 0 / 5 | NON MESURÉ | NON MESURÉ | NON MESURÉ | NON MESURÉ | NON MESURÉ | NON TESTÉ | |
| Dashboard return after cooldown | Warm | 0 / 5 | NON MESURÉ | NON MESURÉ | NON MESURÉ | NON MESURÉ | NON MESURÉ | NON TESTÉ | |
| Heavy page navigation | Both | 0 / 5 | NON MESURÉ | NON MESURÉ | NON MESURÉ | NON MESURÉ | NON MESURÉ | NON TESTÉ | |
| Rapid navigation / stale reads | Warm | 0 / 5 | NON MESURÉ | NON MESURÉ | NON MESURÉ | NON MESURÉ | NON MESURÉ | NON TESTÉ | |
| MCP read-only operations | Warm | 0 / 5 | NON MESURÉ | NON MESURÉ | NON MESURÉ | NON MESURÉ | NON MESURÉ | NON TESTÉ | |

Compute median and P95 from **the actual five observed samples** and retain raw times locally. A P95 derived from just five samples is indicative rather than a reliable production tail-latency estimate; increase samples when making a performance claim. Do not invent baseline numbers, improvements or service-level targets.

## Acceptance and release boundary

Record **VERT** only after observed responsive operation with no duplicate-request storm, unexpected private data exposure, stuck state or unacceptable slowdown relative to the owner's known-good instance. Record **ROUGE** with a reproducible sanitized trace. Record **NON TESTÉ** whenever the real instance, provider or timings are unavailable; never convert CI unit-test success into a real-world performance measurement.

For the functional acceptance gate also complete `docs/JARVIS_1.5.1_ACCEPTANCE.md`, and for isolated deployment and safe rollback follow the public installation guide `SETUP.md`. These checks are complementary: Rust/JavaScript/Docker CI cannot by itself validate browser responsiveness or external integrations.
