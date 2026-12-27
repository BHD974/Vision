"""Real SFTP transport, disposable CI container only; no external connections."""
import asyncio
import hashlib
import json
import os
from pathlib import Path
import secrets
import socket
import sys

import asyncssh

from runner import ENVIRONMENT, PACKAGE, PASSWORD
from sftp_config import CONFIG, IDENTITY, KNOWN_HOSTS, SECRETS, load_sftp
from socket_server import SOCKET


def write_private(path, data):
    with path.open("xb") as stream:
        stream.write(data)


async def restic(*arguments):
    repo, _ = load_sftp()
    process = await asyncio.create_subprocess_exec(
        "/usr/bin/restic", "--repo", repo, "--password-file", str(PASSWORD),
        "--no-cache", "-o", "sftp.command=/usr/bin/python3 /app/sftp_connect.py",
        *arguments, env=ENVIRONMENT, cwd="/tmp",
        stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.PIPE,
        stdin=asyncio.subprocess.DEVNULL,
    )
    try:
        out, err = await asyncio.wait_for(process.communicate(), 40)
        if process.returncode:
            # Only synthetic diagnostics are possible in this isolated test.
            raise AssertionError("Fixture Restic failed: " + err.decode(errors="replace")[-2000:])
        return out
    finally:
        if process.returncode is None:
            process.kill()
            await process.wait()


async def exchange(frame):
    reader, writer = await asyncio.open_unix_connection(str(SOCKET))
    try:
        writer.write(frame)
        await writer.drain()
        writer.write_eof()
        result = await asyncio.wait_for(reader.read(1025), 110)
        if len(result) > 1024:
            raise AssertionError("Oversized response")
        return result
    finally:
        writer.close()
        await writer.wait_closed()


async def main():
    if os.geteuid() == 0 or os.getenv("VISION_RECOVERY_SFTP_FIXTURE") != "1":
        raise RuntimeError("Disposable unprivileged fixture required")
    if any(SECRETS.iterdir()) or SOCKET.exists():
        raise RuntimeError("Fresh fixture required")
    # The CI bridge is isolated and unexposed. Use this container's own
    # non-loopback address so the production IP restrictions are exercised.
    ip = socket.gethostbyname(socket.gethostname())
    os.umask(0o077)
    root = Path("/repository")
    if any(root.iterdir()):
        raise RuntimeError("Fresh fixture repository required")
    (root / "repo").mkdir()
    host = asyncssh.generate_private_key("ssh-ed25519")
    client = asyncssh.generate_private_key("ssh-ed25519")
    wrong = asyncssh.generate_private_key("ssh-ed25519")

    class Server(asyncssh.SSHServer):
        def begin_auth(self, username):
            return True

        def public_key_auth_supported(self):
            return True

        def validate_public_key(self, username, key):
            return username == "backup" and key == client.convert_to_public()

    listener = await asyncssh.listen(
        ip, 0, server_factory=Server, server_host_keys=[host],
        sftp_factory=lambda chan: asyncssh.SFTPServer(chan, chroot=str(root)),
    )
    port = listener.get_port()
    write_private(SECRETS / CONFIG, json.dumps({
        "ip": ip, "port": port, "user": "backup", "path": "/repo/vision",
    }).encode("ascii"))
    write_private(SECRETS / IDENTITY, client.export_private_key("openssh"))
    known = SECRETS / KNOWN_HOSTS

    def host_line(key):
        return f"[{ip}]:{port} ".encode("ascii") + key.export_public_key("openssh")

    write_private(known, host_line(host))
    write_private(PASSWORD, (secrets.token_hex(32) + "\n").encode("ascii"))
    process = None
    try:
        # Only the disposable fixture, never the runner, initializes a repository.
        await restic("init")
        config = json.loads(await restic("cat", "config"))
        process = await asyncio.create_subprocess_exec(
            sys.executable, "/app/runner.py", "--serve-sftp",
            env=ENVIRONMENT, stdin=asyncio.subprocess.DEVNULL,
            stdout=asyncio.subprocess.DEVNULL, stderr=asyncio.subprocess.DEVNULL,
        )
        for _ in range(100):
            if SOCKET.is_socket():
                break
            if process.returncode is not None:
                raise RuntimeError("Fixture runner exited")
            await asyncio.sleep(0.05)
        if not SOCKET.is_socket():
            raise RuntimeError("Fixture socket missing")
        identity = json.loads(await exchange(b"VPROBE1\n"))
        assert identity["repositoryId"] == config["id"]
        known.write_bytes(host_line(wrong))
        try:
            assert not await exchange(b"VPROBE1\n"), "Wrong SSH host key accepted"
        finally:
            known.write_bytes(host_line(host))
        payload = json.dumps({
            "manifest": {"schema": 1, "selectionComplete": True},
            "fixture": secrets.token_hex(32),
        }).encode("ascii")
        digest = hashlib.sha256(payload).hexdigest()
        request = "a" * 32
        repository = config["id"]
        header = f"VREC3 {len(payload)} {digest} {repository} {request}\n"
        receipt = json.loads(await exchange(header.encode("ascii") + payload))
        assert receipt["repositoryId"] == repository
        assert receipt["readbackVerified"] and receipt["sha256"] == digest
        snapshot = receipt["snapshotId"]
        observed = await restic("dump", snapshot, "/" + PACKAGE)
        assert observed == payload
        discovery = json.loads(await exchange(
            f"VDISCOVER1 {repository} {request}\n".encode("ascii"),
        ))
        assert discovery["snapshotId"] == snapshot
        verified = json.loads(await exchange(
            f"VVERIFY1 {repository} {snapshot} {digest} {len(payload)}\n".encode("ascii"),
        ))
        assert verified == receipt
        snapshots = json.loads(await restic("snapshots", "--json"))
        assert len(snapshots) == 1 and snapshots[0]["id"] == snapshot
        assert (root / "repo/vision/config").is_file()
        print("Real SFTP: pinned SSH, backup, discovery, exact readback, wrong host key refusal: OK")
    finally:
        if process is not None and process.returncode is None:
            process.terminate()
            await asyncio.wait_for(process.wait(), 10)
        listener.close()
        await listener.wait_closed()


if __name__ == "__main__":
    asyncio.run(main())
