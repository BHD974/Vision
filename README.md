<p align="center">
  <img src="src/logo.png" alt="Vision Logo" width="250">
</p>

<h1 align="center">Vision</h1>

<p align="center">
  <strong>Self-hosted intelligent media management platform</strong>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Version-2.1.1-0078D4?style=flat-square">
  <img src="https://img.shields.io/badge/Rust-Backend-DEA584?style=flat-square&logo=rust">
  <img src="https://img.shields.io/badge/JavaScript-Frontend-F7DF1E?style=flat-square&logo=javascript&logoColor=black">
  <img src="https://img.shields.io/badge/Docker-Supported-2496ED?style=flat-square&logo=docker&logoColor=white">
  <img src="https://img.shields.io/badge/Self--Hosted-Yes-2EA44F?style=flat-square">
</p>

<p align="center">
  <img src="https://img.shields.io/github/stars/BHD974/Vision?style=flat-square">
  <img src="https://img.shields.io/github/forks/BHD974/Vision?style=flat-square">
  <img src="https://img.shields.io/github/issues/BHD974/Vision?style=flat-square">
  <img src="https://img.shields.io/github/last-commit/BHD974/Vision?style=flat-square">
</p>

<p align="center">
  <a href="#features">Features</a> •
  <a href="#integrations">Integrations</a> •
  <a href="#installation">Installation</a> •
  <a href="#documentation">Documentation</a> •
  <a href="#contributing">Contributing</a>
</p>

<p align="center"><i>Vision analyses. Jarvis assists. You decide.</i></p>

## Overview

**Vision** is a self-hosted media management platform designed to bring your entire media ecosystem together in a single, unified web interface.

Built with Rust, Axum and native JavaScript, Vision combines media discovery, library management, monitoring, analytics and intelligent diagnostics without replacing your existing services.

Vision is an administrator-only control centre for self-hosted media infrastructure, not an end-user streaming or request portal. This branch documents **Vision 2.1.1 — Infinity Polish (Infinity Stone)**. The source version and deployed image version are separate; verify the image digest and the reported build before upgrading.

### Design principles

- **Unified** — Manage connected services from a single interface.
- **Self-hosted** — Keep control of your infrastructure and data.
- **Lightweight** — Rust backend and native JavaScript frontend.
- **Modular** — Enable only the features you need.
- **Security-focused** — Protected API routes and encrypted configuration.
- **Human-controlled** — Important supported actions require explicit approval.

## Features

### Media Management

- Unified media library browsing.
- Multi-source media search.
- Manual release discovery.
- Movie and TV show management.
- Music discovery and artist management.
- Media requests through Seerr.
- Whisparr integration.

### Monitoring & Analytics

- Plex, Quven and Jellyfin monitoring.
- Active playback sessions.
- Unified media history.
- Recently added media.
- Interactive playback charts with daily, monthly and yearly views.
- Tdarr monitoring.
- Unified download monitoring for RDT-Client, qBittorrent, Transmission and Synology Download Station.
- Portainer container monitoring.

### Downloads

- View supported download clients in one module.
- Add direct links to Synology Download Station and select a configured destination.

### Discovery Intelligence

- Movie and TV show discovery.
- Anime discovery.
- Music discovery powered by Deezer.
- Media suggestions and filtering.

### Infrastructure Intelligence

- **Media Doctor** — Identify media library issues.
- **Storage Optimizer** — Analyse storage usage.
- **Predictive Intelligence** — Identify potential infrastructure issues.
- **Vision Context Engine** — Consolidate contextual information from connected services.

### J.A.R.V.I.S. Gateway

- Dedicated assistant credentials, REST and MCP discovery, bounded performance metrics and 58 registered tools filtered by effective grants. Tool discovery is not permission to execute a specific target.
- Optional per-assistant delegation for Radarr, Sonarr, Lidarr and Seerr after exact selection and explicit confirmation.
- Human Approval Center for release grabs and optional single-use confirmation for exact ARR releases.
- Separate personal history and server-wide playback coverage.
- Compatible MCP or REST assistants can discover their granted tools. Start with a read-only key and follow the [Gateway contract](docs/JARVIS_GATEWAY.md) and [administrator acceptance guide](docs/Operational-acceptance.md).

### What can you ask J.A.R.V.I.S.?

Connect a compatible assistant to Vision's permission-scoped MCP Gateway. The examples below use **generic placeholders**, not real media titles. Actual answers depend on connected services, granted scopes and source coverage.

**Library and quality (read-only)**
- "What is the current resolution and codec of the movie {movie_name}?"
- "Find {series_name} in my library and list missing episodes."
- "Which movies need a quality review?"
- "Which films in {collection_name} are marked watched, unwatched or unknown on my selected Plex profile?"
- "Which series in {library_name} have partially watched seasons?"
- "Compare codecs, resolution, audio languages and logical sizes for films in {collection_name}."
- "Search my music library for {artist_name}."
- "Are any items from collection {collection_name} missing from Radarr?" (Requires a verified external collection ID.)

**History and reports (read-only)**
- "Which movies were imported into Radarr today?"
- "Show Sonarr imports and upgrades this week."
- "Which albums were imported into Lidarr this month?"
- "Which movies have been watched recently on Plex or Quven?"
- "Summarize additions across Radarr, Sonarr and Lidarr for {date}."

ARR import history and Plex/Quven playback history are **separate sources**. Date-based ARR reports use the requested time-zone offset and bounded source pages. Results may be incomplete: a missing result does not prove no event occurred.

**Discovery, operations and diagnostics (read-only)**
- "Search for a higher-quality candidate for {movie_name} without downloading it."
- "What is the state of my Tdarr queue?"
- "Which downloads are currently waiting?"
- "Check the health of my connected services."
- "Which Docker containers are reported by Portainer?"
- "Recommend additions based on the collections I already have." (Recommendations are not proof of availability.)

**Actions requiring human review**
- "Propose adding {movie_name} to my library."
- "Prepare a request for {series_name}."
- "Propose reviewing the quality of {movie_name}."
- "Explain the observed health of {container_name}."
- "What happened to the proposal I submitted?"

**An assistant cannot approve its own Human Approval Center proposals.** Optional delegation is a separate, single-use confirmation contract, enabled explicitly per credential and operation.

### The Infinity Edition — 2.1.1 Infinity Polish

- **ARR Intelligence and Seerr:** exact target and release evidence, bounded searches, durable confirmation/attempt handling and readback. No automatic grabs or retry of uncertain writes.
- **Portainer:** read-only assistant topology and diagnostics, manual administrator controls and alerts. Legacy delegated restart grants are removed.
- **Global Playback:** bounded resumable Plex collector, independent source coverage and six history query modes. No lifetime absence claims.
- **Plex Live First / Native Intelligence:** read catalogue, exact collection membership, shows, seasons, episodes, music and technical metadata directly, without a prior index. Read current video flags for a verified owner profile; absence of a playback counter stays unknown. Batch up to ten exact metadata IDs or up to 100 series flags per call, with optional exact genre details for up to 20 series per call. Follow pagination and preserve provider evidence.
- **Personal History and Memory:** source-bound history indexes, grouped timeline, completion evidence, explicit editable language, genre and season preferences (including Isekai, Ecchi and VRMMO), and scoped local recommendations. Current flags are not play events, completion records or proof of manual marking. Historical genre evidence remains separate from catalogue metadata.
- **Infrastructure Map:** observed inventory, relationships and hypothetical impact, not proof of dependency failure.
- **Media Intelligence:** edition and duplicate evidence, quality review and explained recommendations; no media file access.
- **Sentinel and NAS:** configure DSM File Station, Unraid or TrueNAS for read-only capacity checks. Scheduled checks and capacity alerts are opt-in. TrueNAS requires a trusted CA and WSS. See the [setup guide](docs/Infinity-2.1-upgrade.md).
- **Recovery Center:** opt-in isolated encrypted Restic workflows for supported Vision-owned configuration and selected data. Local, SFTP and S3-compatible destinations; verification and isolated extraction are distinct from production restore. No media, external volume or stack backup.
- **Multi-Agent:** scoped optional local Ollama and public-only NVIDIA advisory routing. No private/confidential or unclassified data sent to external advisory providers; no private-to-cloud fallback.
- **Home Assistant:** administrator-only read-only inventory and explicitly enabled, individually confirmed light on/off actions. No general automation, assistant delegation or automatic retry.
- **Interface:** five languages, local Theme Studio, selected personal profiles, explicit memory controls and coverage indicators. The redundant manual current-status index is retired.

See the [Infinity upgrade guide](docs/Infinity-2.1-upgrade.md) and [Plex live-read contract](docs/Plex-live-first-hotfix.md) for migration, rollback, scoped arguments and provider limitations.

**Validation and limitations.** The 2.1.1 release has passed Rust, JavaScript and Docker validation and a targeted, administrator-authorized live acceptance campaign. These checks do not certify every provider, account, endpoint or hardware configuration. Missing watch counters, inconsistent collection counts and unproven genres remain unknown. Animation classification requires explicit provider evidence. HDR10+ and physical file deduplication are not certified by the available Plex metadata. Global Playback and Personal History keep their own independently scheduled collection and coverage.

### Gateway permissions and example workflows

| Operation | Explicit scope (in addition to applicable access scopes) | Consent and execution |
| --- | --- | --- |
| Radarr film addition | `execute_radarr_add` | Select identity, root and quality profile; confirm exact intent |
| Sonarr series addition | `execute_sonarr_add` | Select identity, type, root, profile and seasons; confirm |
| Lidarr artist addition | `execute_lidarr_add` | Select MusicBrainz identity and configured profiles/root; confirm |
| Seerr request | `execute_seerr_request` | Select media, format, destination and seasons; confirm |
| ARR release grab | `execute_arr_grab` | Exact candidate, fresh validation and explicit consent |
| Eligible rejected release | `execute_arr_override` plus grab grant | Separate rejection consent; technical or unknown blocks remain blocked |
| Download Station | Read-only download access | No assistant task mutation |

Begin with a dedicated read-only key. Discover permitted tools rather than assuming a grant. For an eligible delegated operation, prepare, present the exact target and effects, obtain fresh affirmative consent (typed or spoken), confirm once and inspect the durable status. If the outcome is uncertain, do not retry. Human-review workflows remain available independently. See the [confirmation contract](docs/Operational-confirmation-contract.md) and [administrator acceptance](docs/Operational-acceptance.md).

### Personalization

Persistent binary settings use keyboard-accessible switches. Green with the thumb on the right means enabled. Gray with the thumb on the left means disabled. Use Space to toggle and retain the existing save step for each form. Multiple selections and partially selected module groups keep checkboxes.

- Theme Studio.
- Customizable appearance.
- Module visibility management.
- Persistent user configuration.
- English, French, Spanish, Italian and German interface languages.
- English by default on first use; saved language preferences are retained.

### Notifications

- Gotify integration.
- Radarr, Sonarr and optional Lidarr notifications with media details and posters or album artwork; music collection is opt-in.
- Independent category delays/priorities and optional Tdarr codec/season waiting policy.
- Movie editions read from Radarr filenames (for example, `{edition-IMAX}`).
- Grouped episode notifications.
- Separate notification language, following the interface by default.
- Centralized notification management.

## Integrations

Vision brings together the following services:

| Service | Category | Integration |
| :--- | :--- | :---: |
| [Radarr](https://radarr.video/) | Movie management | Supported |
| [Sonarr](https://sonarr.tv/) | TV show management | Supported |
| [Prowlarr](https://prowlarr.com/) | Indexer management | Supported |
| [Lidarr](https://lidarr.audio/) | Music management | Supported |
| [Plex](https://www.plex.tv/) | Media server | Supported |
| [Quven](https://quven.tv/) | Media server | Supported |
| [Jellyfin](https://jellyfin.org/) | Media server | Supported |
| [Whisparr](https://whisparr.com/) | Media management | Supported |
| [Seerr](https://github.com/seerr-team/seerr) | Media requests | Supported |
| [Tdarr](https://home.tdarr.io/) | Media processing | Supported |
| [Gotify](https://gotify.net/) | Notifications | Supported |
| [RDT-Client](https://github.com/rogerfar/rdt-client) | Download monitoring | Supported |
| [qBittorrent](https://www.qbittorrent.org/) | Downloads | Supported |
| [Transmission](https://transmissionbt.com/) | Downloads | Supported |
| Synology Download Station | Downloads | Supported |
| [Portainer](https://www.portainer.io/) | Container monitoring | Supported |
| Synology DSM File Station | NAS capacity | Optional read-only |
| Unraid | NAS capacity | Optional read-only |
| TrueNAS 25.10 | NAS capacity over trusted TLS | Optional read-only |
| [Home Assistant](https://www.home-assistant.io/) | Home automation | Optional inventory and narrow administrator-confirmed light control |
| [Deezer](https://www.deezer.com/) | Music discovery | Supported |
| Wikipedia / Wikidata | Read-only web intelligence | Optional |
| TMDb / TheTVDB | Read-only identity and metadata | Optional configuration |

Representative Gateway read permissions (also grant `mcp` for tool access):

| Area | Scope | Boundary |
| --- | --- | --- |
| Service inventory and health; Gotify evidence | `integrations` | Configuration differs from reachability; no assistant notifications |
| ARR catalogues, profiles, release candidates and import history; Plex live catalogue and metadata; Lidarr/Deezer comparisons | `libraries` | Metadata and bounded evidence; no implied write access |
| Seerr requests | `requests` | Request receipt/approval differs from availability |
| Plex live playback | `playback` | Not past viewing history |
| Selected personal history and current Plex video status | `personal_history` | No alternate account or global fallback; flags are not plays |
| Explicit personal preferences | `memory_read` | Read-only typed administrator statements, no operational grants |
| Global Plex playback | `global_history` | Cross-profile modes additionally require personal history |
| ARR/RDT/DSM downloads | `downloads` | Observation; no task control through assistants |
| Portainer inventory | `portainer` | Read-only diagnostics |
| Tdarr | `tdarr` | Available metrics, including limited Free projections |
| Discovery and diagnostics | `intelligence` | Optional extra scopes enable additional evidence |
| Web identity sources | `web` | Read-only; no provider credentials exposed |
| Human proposal review requests | `propose` | Cannot approve or execute own proposals |

Not every configured integration exposes the same data through Gateway. See the [Gateway contract](docs/JARVIS_GATEWAY.md); discover the actual tools with your credential. Integration availability, provider versions and real acceptance are separate from implementation support.

Vision complements these services rather than replacing them. Downloads, imports, upgrades and media file operations remain the responsibility of the connected applications.

## Installation

### Docker

Docker is the recommended deployment method.

### Requirements

- Docker Engine.
- Docker Compose or Portainer.
- A persistent configuration volume.
- Access to the services you wish to integrate.

The public Docker image is `ghcr.io/bhd974/vision:latest`. Public image publication is a separate release step. Check the version and immutable digest before using a new release.

Set `ARR_MANAGER_ACCESS_TOKEN` in your `.env` file before starting the supplied Compose stack:

```bash
docker compose up -d
```

Follow the installation guide for deployment and configuration instructions.

**[Docker Installation & Setup Guide](SETUP.md)**

### Getting started

1. Deploy Vision using Docker.
2. Open the Vision web interface.
3. Complete the initial configuration.
4. Configure your connected services.
5. Enable the modules you wish to use.

## Documentation

| Documentation | Description |
| :--- | :--- |
| [Installation & Setup](SETUP.md) | Deployment and configuration |
| [Discovery Intelligence](docs/DISCOVERY_INTELLIGENCE.md) | Media discovery |
| [Multi-source Search](docs/multi-source-search.md) | Unified media search |
| [Lidarr Integration](docs/LIDARR_INTEGRATION.md) | Music management |
| [Quven Integration](docs/QUVEN_INTEGRATION.md) | Media server integration |
| [Seerr Integration](docs/SEERR_INTEGRATION.md) | Media requests |
| [Tdarr Integration](docs/TDARR_INTEGRATION.md) | Media processing monitoring |
| [J.A.R.V.I.S. Gateway](docs/JARVIS_GATEWAY.md) | Gateway architecture |
| [Human Approval Center](docs/HUMAN_APPROVAL_MCP.md) | Approval and permission controls |
| [Operational confirmation](docs/Operational-confirmation-contract.md) | Exact consent and delegated execution |
| [OpenUltron compatibility](docs/OpenUltron-compatibility.md) | Recommended assistant and client limitations |
| [Administrator acceptance](docs/Operational-acceptance.md) | Isolated validation and release checks |
| [Theme Studio](docs/theme-studio.md) | Interface customization |
| [Languages](docs/i18n.md) | Interface and notification languages |
| [Infinity upgrade and acceptance](docs/Infinity-2.1-upgrade.md) | 2.1.x migration, rollback, limitations and verification |
| [Plex Live First / Native Intelligence](docs/Plex-live-first-hotfix.md) | Current owner flags, live catalogue and grouped metadata |
| [Agent Evaluation Lab](docs/Agent-evaluation.md) | Offline synthetic component replay |
| [Infinity Memory](docs/Infinity-memory.md) | Personal history, explicit preferences and current Plex status |
| [Infinity Recovery](docs/Infinity-recovery.md) | Supported encrypted backup and isolated recovery |
| [Infinity Multi-Agent](docs/Infinity-multi-agent.md) | Optional local and public advisory boundaries |
| [Infinity Home Assistant](docs/Infinity-home-assistant.md) | Narrow administrator controls |
| [Changelog](CHANGELOG.md) | Release history |

## Technology Stack

| Component | Technology |
| :--- | :--- |
| Backend | Rust |
| Web framework | Axum |
| Frontend | Native JavaScript |
| Interface | HTML / CSS |
| Deployment | Docker |
| Communication | REST API / MCP |

The frontend does not require a separate build process.

## Development

### Prerequisites

- Rust toolchain.
- Cargo.
- Node.js.
- Git.

### Build and test

From the repository root:

```bash
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --all-targets
node --test 'tests/**/*.test.js'
```

### Run locally

Use a dedicated development secret containing at least 32 characters. Never reuse your production secret.

```bash
export ARR_MANAGER_ACCESS_TOKEN='replace-with-unique-development-secret-32-plus-chars'
export ARR_MANAGER_CONFIG_DIR='./config-dev'

cargo run --locked
```

On Windows, configure the equivalent environment variables in your preferred terminal.

The application listens on port `8080`.

| Endpoint | URL |
| :--- | :--- |
| Web interface | http://127.0.0.1:8080 |
| Health check | http://127.0.0.1:8080/health |

For local Docker development, use an untracked `.env` file and a dedicated persistent configuration volume.

**Never use your production configuration directory for development or testing.**

### Environment variables

| Variable | Description |
| :--- | :--- |
| `ARR_MANAGER_ACCESS_TOKEN` | Required secret containing at least 32 characters. Used for encrypted configuration and sessions. |
| `ARR_MANAGER_CONFIG_DIR` | Configuration storage directory. Defaults to `/config`. |
| `ARR_MANAGER_TRUSTED_PROXY` | Optional trusted proxy IP address. |
| `RUST_LOG` | Logging level. Defaults to `info`. |
| `PLEX_STATS_RETENTION_DAYS` | Plex statistics retention, from 1 to 365 days. Defaults to 90 and can be overridden by saved settings. |

Only the configured trusted proxy may supply accepted `X-Forwarded-For` headers.

### Configuration migration

When migrating legacy encrypted configuration files, Vision may create a backup with the `.enc.legacy.bak` extension.

Always work with a copy of your configuration, preserve your original access token and renew existing sessions after an update. Back up the entire persistent configuration directory and pin the last known-good image digest before migrating. To roll back, stop the candidate, reconcile pending/uncertain operations against their providers, retain the current attempt ledger as evidence, and restore the compatible snapshot with its original token and pinned image. Never resume writes automatically from a stale snapshot.

## Architecture

Vision uses a modular architecture that separates application logic, service integrations, security, storage and the web interface.

```text
src/
├── main.rs          Application entry point
├── startup.rs       Application initialization
├── app.rs           Application routing
├── domain/          Business logic
├── integrations/    External service integrations
├── security/        Authentication and security
├── storage/         Configuration and persistence
└── web/             Web interface
```

The shared ARR client enforces network security policies and server-side authentication.

```mermaid
flowchart TD
    Admin[Administrator browser] --> Session[Session and origin guards]
    Agent[External assistant] --> Gateway[Bearer REST / MCP Gateway]
    Gateway --> Grants[Scoped tool registry and authorization]
    Session --> Review[Human Approval Center]
    Grants --> Reads[Bounded read projections]
    Grants --> Consent[Exact intent and single-use consent]
    Consent --> Ledger[Durable attempt and fresh validation]
    Review --> Ledger
    Reads --> Adapter[Service adapters and network policy]
    Ledger --> Adapter
    Adapter --> Providers[Configured media and infrastructure services]
    Reads --> State[Local encrypted settings and indexes]
    Ledger --> State
```

The read and write paths have different authorization boundaries. Provider responses are untrusted; only the backend holds upstream credentials. The consent path cannot self-approve a human proposal. Vision never mounts media storage.

API routes are protected by default, except for explicitly public account routes.

## Security

Security and user control are core principles of Vision.

- Keep API credentials and access tokens out of Git.
- Use a strong, unique access token.
- Protect your persistent configuration volume.
- Use HTTPS when exposing Vision remotely.
- Configure trusted proxies explicitly.
- Never mount your media storage directly into Vision.
- Keep your production and development environments separate.

Vision does not directly modify media files. Supported media requests require explicit user confirmation.

If you discover a security vulnerability, please avoid publishing sensitive details in a public issue.

## Contributing

Community feedback and contributions are welcome.

You can help improve Vision by:

- Reporting bugs.
- Suggesting new features.
- Improving documentation.
- Reviewing the source code.
- Testing integrations.
- Proposing improvements through pull requests.

Please discuss major changes before starting implementation.

All proposed changes are subject to review before being merged into the project.

### Community

- [Report a bug](https://github.com/BHD974/Vision/issues/new)
- [Request a feature](https://github.com/BHD974/Vision/issues/new)
- [View open issues](https://github.com/BHD974/Vision/issues)
- [View pull requests](https://github.com/BHD974/Vision/pulls)


## License

Copyright © 2026 BHD974. All rights reserved.

Vision is free to use for personal, non-commercial purposes.

Source code is publicly available for transparency,
security auditing and community contributions.

Redistribution, commercial use and distribution of modified
versions require prior written permission.


<p align="center">
  <strong>VISION</strong>
</p>

<p align="center">
  Vision analyses. Jarvis assists. You decide.
</p>

<p align="center">
  If you find this project useful, consider giving it a star.
</p>

<p align="center">
  <a href="https://github.com/BHD974/Vision">
    <img src="https://img.shields.io/github/stars/BHD974/Vision?style=for-the-badge&logo=github&label=Star%20Vision">
  </a>
</p>
