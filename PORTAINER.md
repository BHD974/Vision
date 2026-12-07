# Vision — Portainer deployment

Create a stack using the repository's [compose.yaml](compose.yaml). Define `ARR_MANAGER_ACCESS_TOKEN` in the private stack environment as a unique random secret of at least 32 characters. Preserve it across updates.

Replace `./config` with a persistent absolute host path writable by UID 10001, or use a dedicated named volume mounted at `/config`. Ensure the public GHCR image is available before deployment. No private registry credentials should be needed for a public image.

Deploy the stack, then open `http://SERVER_IP:8080` on a trusted network. Check `/health` and configure integrations in the interface. Restrict the port to trusted networks and use HTTPS for remote access. Back up the configuration and secret before updates. Do not mount media storage into Vision.
