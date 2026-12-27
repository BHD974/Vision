"""Private single-job Unix transport. No network listener or commands."""
import asyncio
import hashlib
import hmac
import json
import os
from pathlib import Path
import re
import socket
import stat
import struct

from runner import (
    MAX_PACKAGE, Refused, backup, check_environment, discover_snapshot,
    read_snapshot, repository_identity, retention_preview, verify_snapshot,
)

DIRECTORY = Path("/run/vision-recovery")
SOCKET = DIRECTORY / "runner.sock"
INPUT_TIMEOUT = 30
JOB_TIMEOUT = 225
MAX_HEADER = 256
VERIFY_TIMEOUT = 130


def check_directory():
    meta = DIRECTORY.lstat()
    if (
        not stat.S_ISDIR(meta.st_mode)
        or meta.st_uid != os.geteuid()
        or meta.st_mode & 0o077
    ):
        raise Refused()


def trusted_peer(writer):
    connection = writer.get_extra_info("socket")
    credentials = connection.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12)
    _, uid, _ = struct.unpack("3i", credentials)
    return uid == os.geteuid()


async def frame(reader, header):
    match = re.fullmatch(rb"VREC3 ([1-9][0-9]{0,8}) ([0-9a-f]{64}) ([0-9a-f]{64}) ([0-9a-f]{32})\n", header)
    if not match:
        raise Refused()
    size = int(match[1])
    if size > MAX_PACKAGE:
        raise Refused()
    data = await reader.readexactly(size)
    if await reader.read(1):
        raise Refused()
    digest = hashlib.sha256(data).hexdigest()
    if not hmac.compare_digest(digest.encode("ascii"), match[2]):
        raise Refused()
    return data, digest, match[3].decode("ascii"), match[4].decode("ascii")


async def serve():
    check_directory()
    os.umask(0o077)
    active = False

    async def handle(reader, writer):
        nonlocal active
        owns_slot = False
        try:
            if active or not trusted_peer(writer):
                return
            active = True
            owns_slot = True
            check_environment()
            async def request():
                header = await reader.readline()
                if header == b"VPROBE1\n":
                    if await reader.read(1):
                        raise Refused()
                    return None
                discovery = re.fullmatch(
                    rb"VDISCOVER1 ([0-9a-f]{64}) ([0-9a-f]{32})\n", header,
                )
                if discovery:
                    if await reader.read(1):
                        raise Refused()
                    return ("discover", *(part.decode("ascii") for part in discovery.groups()))
                retention = re.fullmatch(
                    rb"VRETENTION1 ([0-9a-f]{64}) ([1-9][0-9]{0,2}) ([1-9][0-9]{0,2}) ([1-9][0-9]{0,2})\n",
                    header,
                )
                if retention:
                    if await reader.read(1):
                        raise Refused()
                    return ("retention", retention[1].decode("ascii"),
                            *(int(part) for part in retention.groups()[1:]))
                verification = re.fullmatch(
                    rb"(VVERIFY1|VREAD1) ([0-9a-f]{64}) ([0-9a-f]{64}) ([0-9a-f]{64}) ([1-9][0-9]{0,8})\n",
                    header,
                )
                if verification:
                    size = int(verification[5])
                    if size > MAX_PACKAGE or await reader.read(1):
                        raise Refused()
                    operation = "read" if verification[1] == b"VREAD1" else "verify"
                    return (operation, *(part.decode("ascii") for part in verification.groups()[1:4]), size)
                return ("backup", *await frame(reader, header))

            incoming = await asyncio.wait_for(request(), INPUT_TIMEOUT)
            if incoming is None:
                receipt = await repository_identity()
            elif incoming[0] == "discover":
                receipt = await asyncio.wait_for(discover_snapshot(*incoming[1:]), VERIFY_TIMEOUT)
            elif incoming[0] == "retention":
                receipt = await asyncio.wait_for(retention_preview(*incoming[1:]), VERIFY_TIMEOUT)
            elif incoming[0] == "read":
                data = await asyncio.wait_for(read_snapshot(*incoming[1:]), VERIFY_TIMEOUT)
                async def send():
                    view = memoryview(data)
                    for offset in range(0, len(view), 65536):
                        writer.write(view[offset:offset + 65536])
                        await writer.drain()
                await asyncio.wait_for(send(), 20)
                return
            elif incoming[0] == "verify":
                receipt = await asyncio.wait_for(verify_snapshot(*incoming[1:]), VERIFY_TIMEOUT)
            else:
                _, data, digest, repository_id, request_id = incoming
                receipt = await asyncio.wait_for(backup(data, digest, repository_id, request_id), JOB_TIMEOUT)
            writer.write(json.dumps(receipt, separators=(",", ":")).encode("ascii") + b"\n")
            await asyncio.wait_for(writer.drain(), 5)
        except Exception:
            # Empty response is deliberately ambiguous; never retry automatically.
            pass
        finally:
            writer.close()
            try:
                await asyncio.wait_for(writer.wait_closed(), 5)
            except Exception:
                pass
            if owns_slot:
                active = False

    # Refuse stale paths rather than deleting an unverified socket.
    if SOCKET.exists() or SOCKET.is_symlink():
        raise Refused()
    # The socket must be private from the instant bind publishes its path.
    # No handler can run while the temporary, stricter umask is installed.
    previous_umask = os.umask(0o177)
    try:
        server = await asyncio.start_unix_server(
            handle, path=SOCKET, limit=MAX_HEADER, start_serving=False,
        )
    finally:
        os.umask(previous_umask)
    try:
        if stat.S_IMODE(SOCKET.lstat().st_mode) != 0o600:
            raise Refused()
        async with server:
            await server.serve_forever()
    finally:
        server.close()
        await server.wait_closed()
