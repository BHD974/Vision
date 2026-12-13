<p align="center">
  <img src="src/logo.png" alt="Vision Logo" width="250">
</p>

<h1 align="center">Vision</h1>

<p align="center">
  <strong>Self-hosted intelligent media management platform</strong>
</p>

<p align="center">
  One dashboard. Multiple services. Full control.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Version-1.5.2-0078D4?style=flat-square">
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

<p align="center">
  <i>Vision analyses. Jarvis assists. You decide.</i>
</p>

---

## Overview

**Vision** is a self-hosted media management platform designed to bring your entire media ecosystem together in a single, unified web interface.

Built with Rust, Axum and native JavaScript, Vision combines media discovery, library management, monitoring, analytics and intelligent diagnostics without replacing your existing services.

Vision is designed for homelab enthusiasts, media server administrators and anyone looking for greater visibility and control over their media infrastructure.

### Design principles

- **Unified** — Manage connected services from a single interface.
- **Self-hosted** — Keep control of your infrastructure and data.
- **Lightweight** — Rust backend and native JavaScript frontend.
- **Modular** — Enable only the features you need.
- **Security-focused** — Protected API routes and encrypted configuration.
- **Human-controlled** — Important supported actions require explicit approval.

---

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
- Unified download monitoring for RDT-Client, qBittorrent and Synology Download Station.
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

### Vision 1.5.2 — J.A.R.V.I.S. expansion

- 42 permission-scoped MCP tools for media searches, quality details, history, collection audits, service diagnostics and external metadata.
- Human Approval Center with separate authenticated confirmation for supported Seerr and Radarr/Sonarr additions. No immediate ARR search or assistant execution.
- Read-only external metadata and bounded source coverage; incomplete results are explicitly identified.
- Frontend loading, security and notification improvements. Live integration and performance acceptance remain to be verified.

### J.A.R.V.I.S. Gateway

- Permission-controlled gateway.
- MCP integration capabilities.
- Human Approval Center.
- Explicit confirmation for supported media requests.
- Controlled access to connected services.

### What can you ask J.A.R.V.I.S.?

Connect a compatible assistant to Vision's permission-scoped MCP Gateway. The examples below use **generic placeholders**, not real media titles. Actual answers depend on connected services, granted scopes and source coverage.

**Library and quality (read-only)**
- "What is the current resolution and codec of the movie {movie_name}?"
- "Find {series_name} in my library and list missing episodes."
- "Which movies need a quality review?"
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
- "Prepare a restart proposal for {container_name}."
- "What happened to the proposal I submitted?"

**An assistant can propose, but cannot approve or execute its own proposals.** Supported execution paths require a separate authenticated human decision and explicit confirmation; other actions remain proposal-only in the 1.5.2.

### Personalization

- Theme Studio.
- Customizable appearance.
- Module visibility management.
- Persistent user configuration.
- English, French, Spanish, Italian and German interface languages.
- English by default on first use; saved language preferences are retained.

### Notifications

- Gotify integration.
- Radarr and Sonarr notifications with media details and posters.
- Movie editions read from Radarr filenames (for example, `{edition-IMAX}`).
- Grouped episode notifications.
- Separate notification language, following the interface by default.
- Centralized notification management.

---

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
| Synology Download Station | Downloads | Supported |
| [Portainer](https://www.portainer.io/) | Container monitoring | Supported |
| [Deezer](https://www.deezer.com/) | Music discovery | Supported |

Vision complements these services rather than replacing them. Downloads, imports, upgrades and media file operations remain the responsibility of the connected applications.

---

## Installation

### Docker

Docker is the recommended deployment method.

### Requirements

- Docker Engine.
- Docker Compose or Portainer.
- A persistent configuration volume.
- Access to the services you wish to integrate.

The public Docker image is `ghcr.io/bhd974/vision:latest`.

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

---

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
| [Theme Studio](docs/theme-studio.md) | Interface customization |
| [Languages](docs/i18n.md) | Interface and notification languages |
| [Changelog](CHANGELOG.md) | Release history |

---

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

---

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

Always work with a copy of your configuration, preserve your original access token and renew existing sessions after an update.

---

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

API routes are protected by default, except for explicitly public account routes.

---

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

---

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


---

## License

Copyright © 2026 BHD974. All rights reserved.

Vision is free to use for personal, non-commercial purposes.

Source code is publicly available for transparency,
security auditing and community contributions.

Redistribution, commercial use and distribution of modified
versions require prior written permission.

---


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
