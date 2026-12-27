"""Real Restic HTTPS against an emulated S3 service, disposable CI only."""
import asyncio
import hashlib
import ipaddress
import json
import os
from pathlib import Path
import secrets
import socket
import subprocess
import sys
import threading

import boto3
from botocore.config import Config
from moto.server import create_backend_app
from werkzeug.serving import make_server

from runner import ENVIRONMENT, PACKAGE, PASSWORD
from s3_config import CA, CONFIG, CREDENTIALS, SECRETS, load_s3
from socket_server import SOCKET

BUCKET = "vision-recovery-fixture"
PREFIX = "recovery/vision"


def write_private(path, data):
    with path.open("xb") as stream:
        stream.write(data)


def certificate(root, name, ip):
    cert, key = root / (name + ".pem"), root / (name + ".key")
    subprocess.run(
        ["/usr/bin/openssl", "req", "-x509", "-newkey", "rsa:2048",
         "-nodes", "-days", "1", "-subj", "/CN=vision-ci-fixture",
         "-addext", f"subjectAltName=IP:{ip}",
         "-keyout", str(key), "-out", str(cert)],
        check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        env=ENVIRONMENT, timeout=15,
    )
    return cert, key


async def restic(*arguments):
    repo, options, environment = load_s3()
    process = await asyncio.create_subprocess_exec(
        "/usr/bin/restic", "--repo", repo, "--password-file", str(PASSWORD),
        "--no-cache", *options, *arguments,
        env={**ENVIRONMENT, **environment}, cwd="/tmp",
        stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.PIPE,
        stdin=asyncio.subprocess.DEVNULL,
    )
    try:
        out, err = await asyncio.wait_for(process.communicate(), 40)
        if process.returncode:
            raise AssertionError("Synthetic Restic failed: " + err.decode(errors="replace")[-2000:])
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
    if os.geteuid() == 0 or os.getenv("VISION_RECOVERY_S3_FIXTURE") != "1":
        raise RuntimeError("Disposable unprivileged fixture required")
    if any(SECRETS.iterdir()) or SOCKET.exists():
        raise RuntimeError("Fresh fixture required")
    os.umask(0o077)
    ip = str(ipaddress.IPv4Address(socket.gethostbyname(socket.gethostname())))
    cert, key = certificate(Path("/tmp"), "fixture-tls", ip)
    wrong, _ = certificate(Path("/tmp"), "wrong-tls", ip)
    access = secrets.token_hex(12)
    secret = secrets.token_hex(24)
    os.environ["S3_IGNORE_SUBDOMAIN_BUCKETNAME"] = "true"
    app = create_backend_app("s3")
    signed = []

    def fixture_app(environ, start_response):
        # Record signature scheme and credential ID only, never raw headers.
        auth = environ.get("HTTP_AUTHORIZATION", "")
        signed.append(auth.startswith("AWS4-HMAC-SHA256 ")
                      and f"Credential={access}/" in auth)
        return app(environ, start_response)

    server = make_server(ip, 0, fixture_app, threaded=True,
                         ssl_context=(str(cert), str(key)))
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    port = server.server_port
    process = None
    try:
        write_private(SECRETS / CONFIG, json.dumps({
            "ip": ip, "port": port, "bucket": BUCKET,
            "prefix": PREFIX, "region": "us-east-1",
        }).encode("ascii"))
        write_private(SECRETS / CREDENTIALS, (
            f"[default]\naws_access_key_id={access}\n"
            f"aws_secret_access_key={secret}\n"
        ).encode("ascii"))
        trust = SECRETS / CA
        write_private(trust, cert.read_bytes())
        write_private(PASSWORD, (secrets.token_hex(32) + "\n").encode("ascii"))
        # Only the disposable fixture provisions a bucket and repository.
        client = boto3.client(
            "s3", endpoint_url=f"https://{ip}:{port}", region_name="us-east-1",
            aws_access_key_id=access, aws_secret_access_key=secret,
            verify=str(cert), config=Config(
                signature_version="s3v4", s3={"addressing_style": "path"},
                connect_timeout=5, read_timeout=10, retries={"max_attempts": 0},
                proxies={},
            ),
        )
        client.create_bucket(Bucket=BUCKET)
        signed.clear()
        await restic("init")
        config = json.loads(await restic("cat", "config"))
        assert signed and all(signed), "Restic did not use configured signing identity"
        process = await asyncio.create_subprocess_exec(
            sys.executable, "/app/runner.py", "--serve-s3",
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
        trust.write_bytes(wrong.read_bytes())
        try:
            assert not await exchange(b"VPROBE1\n"), "Wrong TLS trust accepted"
        finally:
            trust.write_bytes(cert.read_bytes())
        payload = json.dumps({
            "manifest": {"schema": 1, "selectionComplete": True},
            "fixture": secrets.token_hex(32),
        }).encode("ascii")
        digest = hashlib.sha256(payload).hexdigest()
        request, repository = "b" * 32, config["id"]
        header = f"VREC3 {len(payload)} {digest} {repository} {request}\n"
        receipt = json.loads(await exchange(header.encode("ascii") + payload))
        assert receipt["repositoryId"] == repository
        assert receipt["readbackVerified"] and receipt["sha256"] == digest
        snapshot = receipt["snapshotId"]
        assert await restic("dump", snapshot, "/" + PACKAGE) == payload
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
        objects = client.list_objects_v2(Bucket=BUCKET)["Contents"]
        assert objects and all(item["Key"].startswith(PREFIX + "/") for item in objects)
        assert any(item["Key"] == PREFIX + "/config" for item in objects)
        assert signed and all(signed)
        print("Restic S3 HTTPS emulator: backup, discovery, exact readback, TLS refusal: OK")
    finally:
        if process is not None and process.returncode is None:
            process.terminate()
            await asyncio.wait_for(process.wait(), 10)
        server.shutdown()
        thread.join(timeout=10)
        server.server_close()


if __name__ == "__main__":
    asyncio.run(main())
