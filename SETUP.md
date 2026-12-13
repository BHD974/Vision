# Vision — Docker installation

Install Docker Engine and Docker Compose. Create a private `.env` file containing `ARR_MANAGER_ACCESS_TOKEN` set to a unique random secret of at least 32 characters. Keep this secret unchanged across updates; it protects encrypted configuration.

```bash
mkdir -p config
sudo chown 10001:10001 config
chmod 700 config
docker compose pull
docker compose up -d
curl http://127.0.0.1:8080/health
```

Open `http://SERVER_IP:8080` on a trusted network. Configure integrations in the interface. Restrict access with a firewall and use HTTPS for remote access. Do not mount media storage into Vision. Back up configuration and the original secret before updating. See [Portainer deployment](PORTAINER.md).
