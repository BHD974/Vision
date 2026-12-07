# Vision 1.0.0

<p align="center">
  <img src="src/logo.png" alt="Vision Logo" width="250">
</p>

Vision is a self-hosted media management dashboard built with Rust, Axum and native JavaScript. It brings connected media services together in a single web interface.

## Features

- Library browsing and manual release discovery with Radarr, Sonarr and Prowlarr.
- Music discovery and artist management with Lidarr and Deezer.
- Media monitoring and history with Plex and Quven.
- Seerr requests, Tdarr monitoring, RDT-Client monitoring and Gotify notifications.
- Media Doctor, Storage Optimizer, Predictive Intelligence and Vision Context Engine.
- Theme Studio, module visibility and a permission-controlled J.A.R.V.I.S. Gateway.

Vision requires explicit confirmation for supported media requests and does not directly modify media files. Connected services retain responsibility for downloads, imports and upgrades.

## Installation

See [local installation](SETUP.md) for Docker Compose and configuration instructions.

## Documentation

- [Discovery](docs/DISCOVERY_INTELLIGENCE.md)
- [Media search](docs/multi-source-search.md)
- [Lidarr](docs/LIDARR_INTEGRATION.md)
- [Quven](docs/QUVEN_INTEGRATION.md)
- [Seerr](docs/SEERR_INTEGRATION.md)
- [Tdarr](docs/TDARR_INTEGRATION.md)
- [Gateway](docs/JARVIS_GATEWAY.md) and [approval controls](docs/HUMAN_APPROVAL_MCP.md)
- [Theme Studio](docs/theme-studio.md)
- [Verification checklist](docs/RECETTE_1.0.0.md)

## Security

Keep API credentials out of Git, use a persistent protected configuration volume, and use HTTPS for remote access. Do not mount media storage into Vision.

## Développer

Le dépôt contient une application Rust/Axum et des modules JavaScript natifs, sans compilation frontend. Depuis la racine du dépôt, avec Rust et Node.js installés :

```bash
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --all-targets
node --test 'tests/**/*.test.js'
```


Pour exécuter Vision localement, fournir **un secret de développement**, différent du secret de production, contenant au moins 32 caractères. Le répertoire de configuration est injectable :

```bash
export ARR_MANAGER_ACCESS_TOKEN='replace-with-unique-development-secret-32-plus-chars'
export ARR_MANAGER_CONFIG_DIR='./config-dev'
cargo run --locked
```

Sous Windows, définir les variables d'environnement équivalentes dans le terminal utilisé. Le serveur écoute sur le port 8080 ; l'URL de santé est `http://127.0.0.1:8080/health`. Pour un lancement Docker local avec `compose.yaml`, utiliser un fichier `.env` non versionné et le volume persistant de configuration décrit dans [SETUP.md](SETUP.md). **Ne jamais pointer des tests ou une prévisualisation vers `/config` de production.**

Variables d'environnement reconnues :

| Variable | Rôle |
| --- | --- |
| `ARR_MANAGER_ACCESS_TOKEN` | Secret obligatoire (au moins 32 caractères) pour la configuration chiffrée et les sessions ; le conserver identique lors d’une migration |
| `ARR_MANAGER_CONFIG_DIR` | Répertoire de stockage ; défaut `/config` |
| `ARR_MANAGER_TRUSTED_PROXY` | Facultatif : IP précise d'un proxy de confiance ; aucun en-tête `X-Forwarded-For` n'est accepté d'un autre pair |
| `RUST_LOG` | Filtrage des journaux `tracing` ; niveau `info` par défaut |
| `PLEX_STATS_RETENTION_DAYS` | Valeur de rétention des observations Plex (1–365 jours, défaut 90), remplacée par le réglage sauvegardé de l'interface |

Au premier lancement avec un fichier de réglages `.enc` hérité, le code peut le migrer vers son format chiffré versionné ; une sauvegarde `*.enc.legacy.bak` est créée auparavant. Travailler **sur une copie** de la configuration et ne jamais changer le token de production. Les sessions existantes devront être renouvelées après une mise à jour.

## Architecture


La séparation actuelle distingue le démarrage (`src/main.rs`, `src/startup.rs`), le routage public/protégé (`src/app.rs`), le domaine métier (`src/domain/`), les intégrations (`src/integrations/`), la sécurité (`src/security/`), le stockage (`src/storage/`) et les modules de l'interface (`src/web/`). Le client ARR mutualisé applique la politique réseau SSRF et l'authentification serveur. Toutes les nouvelles routes `/api` sont protégées par défaut, sauf les routes de compte explicitement publiques.



## License

No license has been assigned. All rights reserved.

*Vision analyses. Jarvis assists. You decide.*
