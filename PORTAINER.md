# Vision — Portainer deployment

Use ghcr.io/bhd974/vision:latest. Verify the published version and digest
before deployment. The floating tag may lag behind the source release.

Create a stack with the public Compose configuration:

    services:
      vision:
        image: ghcr.io/bhd974/vision:latest
        restart: unless-stopped
        ports:
          - "8080:8080"
        environment:
          ARR_MANAGER_ACCESS_TOKEN: ${ARR_MANAGER_ACCESS_TOKEN}
        volumes:
          - vision_config:/config
        security_opt:
          - no-new-privileges:true
    volumes:
      vision_config:

Set a unique secret of at least 32 characters in the protected stack
environment. Restrict access to a trusted network, or use a secure HTTPS
reverse proxy. Configure providers in the UI. Do not mount media, NAS
shares or a production Docker socket.

Preserve the previous image digest, deployment secret and complete
configuration backup before updating. Rollback requires a matching
configuration backup, not merely an older image tag.
See [Infinity upgrade and rollback](docs/Infinity-2.1-upgrade.md).
