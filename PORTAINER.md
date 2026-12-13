# Vision — Portainer deployment

Create a stack using [compose.yaml](compose.yaml). Define `ARR_MANAGER_ACCESS_TOKEN` in the private stack environment as a unique random secret of at least 32 characters. Preserve it across updates.

Replace `./config` with a persistent absolute host path writable by UID 10001, or use a named volume mounted at `/config`. Deploy the public image, open `http://SERVER_IP:8080` on a trusted network and check `/health`. Restrict access and use HTTPS for remote access. Back up configuration and the secret before updates. Do not mount media storage into Vision.
