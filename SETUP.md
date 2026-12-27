# Vision — Installation and upgrade

Use the public image and a trusted Docker host with persistent configuration.
Create an untracked .env containing a unique ARR_MANAGER_ACCESS_TOKEN of at
least 32 characters. Preserve this secret across upgrades, separately from
provider credentials. Run docker compose pull, then docker compose up -d.
Check /health and configure the administrator and providers in the dashboard.
Restrict the published port to a trusted network or use a correctly configured
HTTPS reverse proxy. Do not mount media, NAS shares or Docker sockets.

Before updating, verify the intended image version and immutable digest,
stop the application and back up the entire configuration. Preserve the
deployment secret, permissions and provider identity bindings. Reconcile
uncertain operations before upgrading; never retry an uncertain write.
See [Portainer deployment](PORTAINER.md) and the
[Infinity upgrade guide](docs/Infinity-2.1-upgrade.md).
Public source availability does not itself imply image publication.
