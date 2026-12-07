# Vision — Docker installation

Install Docker Engine and Docker Compose. From the repository root, create a private `.env` file containing `ARR_MANAGER_ACCESS_TOKEN` set to a unique random secret of at least 32 characters. Keep this secret unchanged across updates; it protects encrypted configuration.

On Linux, prepare the persistent bind mount (the container runs as UID 10001):

```bash
mkdir -p config
sudo chown 10001:10001 config
chmod 700 config
```

Ensure the public image `ghcr.io/bhd974/vision:latest` is available before deploying.

```bash
docker compose pull
docker compose up -d
curl http://127.0.0.1:8080/health
```

Open `http://SERVER_IP:8080` on a trusted network and complete initial account setup. Configure integrations in the interface. Restrict access with a firewall; use HTTPS and a trusted reverse proxy for remote access. Do not mount media storage into Vision.

For updates, back up `config` and the original secret securely, then run `docker compose pull` and `docker compose up -d`. Never commit credentials or configuration backups. See [Portainer deployment](PORTAINER.md) for an alternative.
