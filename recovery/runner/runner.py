"""Fixed encrypted backup operation; no shell or arbitrary client paths."""
import asyncio
import hashlib
import hmac
import json
import os
from pathlib import Path
import re
import signal
import stat
import sys

from sftp_config import load_sftp
from s3_config import load_s3
from retention import preview

MAX_PACKAGE = 176 * 1024 * 1024
MAX_STATUS = 1024 * 1024
MAX_CONFIG = 4096
PROBE_TIMEOUT = 15
TIMEOUT = 90
PACKAGE = "vision-recovery-v1.json"
PASSWORD = Path("/run/secrets/vision_recovery_password")
REPOSITORY = Path("/repository")
ENVIRONMENT = {"PATH": "/usr/bin:/bin", "HOME": "/tmp", "LANG": "C.UTF-8"}
SFTP_MODE = sys.argv[1:] == ["--serve-sftp"]
S3_MODE = sys.argv[1:] == ["--serve-s3"]
BASE = (
    "/usr/bin/restic", "--repo", str(REPOSITORY),
    "--password-file", str(PASSWORD), "--no-cache",
)


def backend_command():
    if SFTP_MODE:
        repository, _ = load_sftp()
        options = ("-o", "sftp.command=/usr/bin/python3 /app/sftp_connect.py")
        environment = ENVIRONMENT
    elif S3_MODE:
        repository, options, extra_environment = load_s3()
        environment = {**ENVIRONMENT, **extra_environment}
    else:
        return BASE, ENVIRONMENT
    return (
        ("/usr/bin/restic", "--repo", repository,
         "--password-file", str(PASSWORD), "--no-cache", *options),
        environment,
    )


class Refused(Exception):
    """Fixed failure; never expose input or provider diagnostics."""


def check_environment():
    secret = PASSWORD.lstat()
    if (
        os.geteuid() == 0
        or not stat.S_ISREG(secret.st_mode)
        or secret.st_uid != os.geteuid()
        or secret.st_mode & 0o077
        or secret.st_nlink != 1
        or not 64 <= secret.st_size <= 65
    ):
        raise Refused()
    if SFTP_MODE:
        load_sftp()
    elif S3_MODE:
        load_s3()
    else:
        directory = REPOSITORY.lstat()
        if (
            not stat.S_ISDIR(directory.st_mode)
            or directory.st_uid != os.geteuid()
            or directory.st_mode & 0o022
        ):
            raise Refused()
    with PASSWORD.open("rb") as stream:
        password = stream.read(66)
    if not re.fullmatch(rb"[0-9a-f]{64}\n?", password):
        raise Refused()


def read_frame(stream):
    header = stream.readline(128)
    match = re.fullmatch(rb"VREC1 ([1-9][0-9]{0,8}) ([0-9a-f]{64})\n", header)
    if not match:
        raise Refused()
    size = int(match[1])
    if size > MAX_PACKAGE:
        raise Refused()
    payload = stream.read(size)
    if len(payload) != size or stream.read(1):
        raise Refused()
    digest = hashlib.sha256(payload).hexdigest()
    if not hmac.compare_digest(digest.encode("ascii"), match[2]):
        raise Refused()
    return payload, digest


async def invoke(arguments, payload, maximum):
    """Bound stdout, close stdin, and require a successful process exit."""
    base, environment = backend_command()
    process = await asyncio.create_subprocess_exec(
        *base, *arguments,
        stdin=asyncio.subprocess.PIPE if payload is not None else asyncio.subprocess.DEVNULL,
        stdout=asyncio.subprocess.PIPE,
        stderr=asyncio.subprocess.DEVNULL,
        env=environment,
        cwd="/tmp",
        start_new_session=True,
    )

    async def feed():
        if payload is None:
            return
        view = memoryview(payload)
        for offset in range(0, len(view), 65536):
            process.stdin.write(view[offset:offset + 65536])
            await process.stdin.drain()
        process.stdin.close()
        await process.stdin.wait_closed()

    async def receive():
        output = bytearray()
        while chunk := await process.stdout.read(65536):
            if len(output) + len(chunk) > maximum:
                raise Refused()
            output.extend(chunk)
        return output

    tasks = [asyncio.create_task(feed()), asyncio.create_task(receive())]
    try:
        _, output = await asyncio.wait_for(asyncio.gather(*tasks), TIMEOUT)
        if await asyncio.wait_for(process.wait(), 5) != 0:
            raise Refused()
        return output
    finally:
        for task in tasks:
            if not task.done():
                task.cancel()
        # Restic can spawn SSH; cancel the entire isolated process group.
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        await asyncio.gather(*tasks, return_exceptions=True)
        await process.wait()


async def repository_identity():
    """Authenticate and read only the fixed repository config."""
    raw = await asyncio.wait_for(
        invoke(("--no-lock", "cat", "config"), None, MAX_CONFIG), PROBE_TIMEOUT,
    )
    config = json.loads(raw)
    identity = config.get("id")
    version = config.get("version")
    if (
        not isinstance(identity, str)
        or not re.fullmatch(r"[0-9a-f]{64}", identity)
        or type(version) is not int
        or version not in (1, 2)
    ):
        raise Refused()
    return {"schema": 1, "repositoryId": identity, "repositoryVersion": version}


async def backup(payload, digest, expected_repository=None, request_id=None):
    identity = await repository_identity()
    if expected_repository is not None and identity["repositoryId"] != expected_repository:
        raise Refused()
    arguments = (
        "backup", "--stdin", "--stdin-filename", PACKAGE,
        "--host", "vision-recovery", "--json",
    )
    if request_id is not None:
        arguments += ("--tag", "vision-request-" + request_id)
    status = await invoke(arguments, payload, MAX_STATUS)
    summaries = [
        item for line in status.splitlines()
        if (item := json.loads(line)).get("message_type") == "summary"
    ]
    if len(summaries) != 1:
        raise Refused()
    snapshot = summaries[0].get("snapshot_id")
    if not isinstance(snapshot, str) or not re.fullmatch(r"[0-9a-f]{64}", snapshot):
        raise Refused()
    restored = await invoke(("dump", snapshot, "/" + PACKAGE), None, len(payload))
    if not hmac.compare_digest(restored, payload):
        raise Refused()
    if await repository_identity() != identity:
        raise Refused()
    return {
        "schema": 1,
        "snapshotId": snapshot,
        "repositoryId": identity["repositoryId"],
        "sha256": digest,
        "bytes": len(payload),
        "readbackVerified": True,
    }


async def discover_snapshot(repository_id, request_id):
    """Return only a unique candidate for the exact request tag, never latest."""
    identity = await repository_identity()
    if identity["repositoryId"] != repository_id:
        raise Refused()
    tag = "vision-request-" + request_id
    raw = await invoke(
        ("--no-lock", "snapshots", "--json", "--host", "vision-recovery",
         "--tag", tag), None, MAX_STATUS,
    )
    snapshots = json.loads(raw)
    if snapshots is None:
        snapshots = []
    if not isinstance(snapshots, list) or len(snapshots) > 1024:
        raise Refused()
    ids = []
    for snapshot in snapshots:
        snapshot_id = snapshot.get("id")
        if (
            snapshot.get("hostname") != "vision-recovery"
            or snapshot.get("tags") != [tag]
            or snapshot.get("paths") != ["/" + PACKAGE]
            or not isinstance(snapshot_id, str)
            or not re.fullmatch(r"[0-9a-f]{64}", snapshot_id)
        ):
            raise Refused()
        ids.append(snapshot_id)
    if await repository_identity() != identity:
        raise Refused()
    return {
        "schema": 1, "repositoryId": repository_id, "requestId": request_id,
        "status": "missing" if not ids else "found" if len(ids) == 1 else "ambiguous",
        "snapshotId": ids[0] if len(ids) == 1 else None,
    }


async def retention_preview(repository_id, daily, weekly, monthly):
    """List metadata without locks or changes; bind result to exact repository."""
    identity = await repository_identity()
    if identity["repositoryId"] != repository_id:
        raise Refused()
    raw = await invoke(
        ("--no-lock", "snapshots", "--json", "--host", "vision-recovery"),
        None, MAX_STATUS,
    )
    result = preview(json.loads(raw), PACKAGE, daily, weekly, monthly)
    if await repository_identity() != identity:
        raise Refused()
    return {
        "schema": 1, "repositoryId": repository_id,
        "daily": daily, "weekly": weekly, "monthly": monthly,
        **result,
    }


async def read_snapshot(repository_id, snapshot_id, digest, size):
    """Read and authenticate exact bytes; only the trusted Unix peer may receive them."""
    identity = await repository_identity()
    if identity["repositoryId"] != repository_id:
        raise Refused()
    restored = await invoke(
        ("--no-lock", "dump", snapshot_id, "/" + PACKAGE), None, size,
    )
    if len(restored) != size or not hmac.compare_digest(
        hashlib.sha256(restored).hexdigest(), digest,
    ):
        raise Refused()
    if await repository_identity() != identity:
        raise Refused()
    return restored


async def verify_snapshot(repository_id, snapshot_id, digest, size):
    """Read an exact snapshot without creating or changing any repository data."""
    await read_snapshot(repository_id, snapshot_id, digest, size)
    return {
        "schema": 1, "snapshotId": snapshot_id, "repositoryId": repository_id,
        "sha256": digest, "bytes": size, "readbackVerified": True,
    }


def main():
    if sys.argv[1:] in (["--serve"], ["--serve-sftp"], ["--serve-s3"]):
        from socket_server import serve
        check_environment()
        asyncio.run(serve())
        return
    if len(sys.argv) != 1:
        raise Refused()
    check_environment()
    payload, digest = read_frame(sys.stdin.buffer)
    receipt = asyncio.run(backup(payload, digest))
    print(json.dumps(receipt, separators=(",", ":")))


if __name__ == "__main__":
    try:
        main()
    except Exception:
        # A repository may already contain an unverified snapshot. Never
        # retry, forget, prune, or claim success in the error path.
        print("Recovery failed or unverified", file=sys.stderr)
        sys.exit(1)
