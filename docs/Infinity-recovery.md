# Infinity — Recovery Center

Recovery is optional and administrator-only. It captures supported
Vision-owned configuration and selected local application data into a
closed, bounded package; it does not back up media, NAS contents,
external Docker volumes or stacks. Preserve the deployment secret
separately from the encrypted repository password. Unsupported members,
identity conflicts, invalid settings and incomplete verification fail
closed. No automatic restore or cleanup.

## Independent runner

Build the separately provisioned runner from recovery/runner/Dockerfile.
The application runtime does not include Restic. The trusted runner uses
a fixed repository and backup/dump protocol; no arbitrary commands,
paths or backend options from the browser. Run non-root with read-only
root, no capabilities, bounded memory, process and time limits. Do not
mount the Vision configuration, media storage or Docker socket in it.
The local runner uses network none. Provision an existing Restic
repository independently; no production initialization through Vision.
Use a dedicated owner-only password file containing a separate random
256-bit hex value. Never pass secret values in arguments or logs.

The fixed local --serve mode uses /run/vision-recovery/runner.sock.
A dedicated shared socket directory must be accessible only to Vision
and its trusted runner, with matching UID and owner-only permissions.
Same-UID or root compromise remains outside this boundary. Do not expose
a TCP endpoint. Stale sockets require operator reconciliation.
Enable VISION_RECOVERY_ENABLED=1 only after provisioning and verification.
One Vision instance per configuration root is required.

## Remote destinations

Closed destination IDs local, sftp and s3 bind to separate socket directories.
Vision uses /run/vision-recovery-sftp/runner.sock and
/run/vision-recovery-s3/runner.sock for remote modes; each independent
runner mounts its socket directory at /run/vision-recovery internally.
There is no automatic fallback.

- SFTP --serve-sftp: owner-only /run/secrets/vision_sftp.json with exactly
  ip (literal IPv4), port, user and absolute path; vision_sftp_key
  (dedicated SSH private key) and vision_sftp_known_hosts (one exact
  Ed25519 host key). No DNS, proxy, forwarding, SSH agent or trust-on-first-use.
- S3 --serve-s3: owner-only vision_s3.json with exactly ip (literal IPv4),
  port, bucket, prefix, region; vision_s3_ca.pem (trusted CA for IP-valid
  TLS), vision_s3_credentials (default profile with static access key
  and secret). Fixed HTTPS path-style endpoint. No DNS-based public cloud
  endpoint, arbitrary URL, temporary credentials or insecure TLS option.
  Scope credentials to the intended bucket prefix including lock operations.

Use separate repository passwords, immutable secret mounts and externally
enforced egress to each exact endpoint. The runner does not attest host
firewall rules. Do not enable a remote runner until this boundary is
verified. recovery/runner/render_egress.py renders a dedicated nftables
table from synthetic or operator-provided endpoint parameters; it does
not change the host. A trusted operator provisions a dedicated routed
veth pair per runner and verifies exact endpoint access and refusal of
other IPs, ports, DNS, IPv6, host access and redirects. No shared network
namespace, host networking, NET_ADMIN or Docker socket. Keep the local
runner on network none. Review complete host rules and persist the
required isolation before attaching the runner. This is not a turnkey
Compose deployment.

## Jobs, verification and isolated extraction

Prepare the closed source selection, explicitly confirm a unique request
ID, and observe the durable job and receipt. Duplicate identical IDs
return existing evidence, not another transfer. Interrupted dispatch,
missing receipt or failed readback may indicate an uncertain snapshot.
Never replay or prune automatically; reconcile using exact repository
and snapshot evidence. A verified receipt is not proof of production
recovery. Retention preview is advisory only, with bounded inventory;
no forget, prune or deletion permission.

For a confirmed eligible verified job, isolated extraction requires
VISION_RECOVERY_RESTORE_BUDGET_MIB (64–4096) on the server in addition
to recovery opt-in. The exact snapshot is read over the trusted socket;
the package size, digest, manifest, selected members, current owner
encryption and isolated SQLite checks are validated. No production
restore target or persistent extraction is supplied. No provider
contact or automatic replay. Missing historical identity proof remains
unverified. Supported NAS settings cover local encrypted credentials,
not remote NAS content; restore CA trust separately.

CI uses disposable local Restic, isolated SFTP and S3 HTTPS emulator
fixtures. Actual remote endpoint compatibility, enforced host isolation,
browser verification, recovery drills and production rollback are
separate operator responsibilities. See [upgrade and rollback](Infinity-2.1-upgrade.md).
Restic documentation: https://restic.readthedocs.io/
