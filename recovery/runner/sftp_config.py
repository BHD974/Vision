"""Closed SFTP provisioning contract; no DNS, shell or user-supplied SSH options."""
import ipaddress
import json
import os
from pathlib import Path
import re
import stat

SECRETS = Path("/run/secrets")
CONFIG = "vision_sftp.json"
IDENTITY = "vision_sftp_key"
KNOWN_HOSTS = "vision_sftp_known_hosts"


class InvalidSftp(ValueError):
    """Invalid provisioning, without reflecting any configuration value."""


def private_file(path, maximum):
    meta = path.lstat()
    if (
        not stat.S_ISREG(meta.st_mode)
        or meta.st_uid != os.geteuid()
        or meta.st_mode & 0o077
        or meta.st_nlink != 1
        or not 1 <= meta.st_size <= maximum
    ):
        raise InvalidSftp()
    with path.open("rb") as stream:
        data = stream.read(maximum + 1)
    if not 1 <= len(data) <= maximum:
        raise InvalidSftp()
    return data


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise InvalidSftp()
        result[key] = value
    return result


def load_sftp(root=SECRETS):
    directory = root.lstat()
    if (
        not stat.S_ISDIR(directory.st_mode)
        or directory.st_uid != os.geteuid()
        or directory.st_mode & 0o077
    ):
        raise InvalidSftp()
    config = json.loads(
        private_file(root / CONFIG, 4096), object_pairs_hook=unique_object,
    )
    if not isinstance(config, dict) or set(config) != {"ip", "port", "user", "path"}:
        raise InvalidSftp()
    ip = config["ip"]
    port = config["port"]
    user = config["user"]
    path = config["path"]
    if not isinstance(ip, str):
        raise InvalidSftp()
    address = ipaddress.IPv4Address(ip)
    if (
        address.is_unspecified or address.is_multicast or address.is_link_local
        or address.is_loopback or address.is_reserved
        or type(port) is not int or not 1 <= port <= 65535
        or not isinstance(user, str) or not re.fullmatch(r"[a-zA-Z0-9_][a-zA-Z0-9_-]{0,63}", user)
        or not isinstance(path, str) or len(path) > 240
        or not re.fullmatch(r"/[a-zA-Z0-9_.-]+(?:/[a-zA-Z0-9_.-]+)*", path)
        or any(part in (".", "..") for part in path.split("/"))
    ):
        raise InvalidSftp()
    host = ip if port == 22 else f"[{ip}]:{port}"
    pinned = private_file(root / KNOWN_HOSTS, 4096)
    if not re.fullmatch(
        re.escape(host.encode("ascii")) + rb" ssh-ed25519 [A-Za-z0-9+/]+={0,2}\n?",
        pinned,
    ):
        raise InvalidSftp()
    private_file(root / IDENTITY, 16384)
    repository = f"sftp://{user}@{ip}:{port}/{path}"
    command = (
        "/usr/bin/ssh", "-F", "/dev/null", "-4", "-T",
        "-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=yes",
        "-o", f"UserKnownHostsFile={root / KNOWN_HOSTS}",
        "-o", "GlobalKnownHostsFile=/dev/null", "-o", "UpdateHostKeys=no",
        "-o", "HostKeyAlgorithms=ssh-ed25519",
        "-o", "IdentitiesOnly=yes", "-o", "IdentityAgent=none",
        "-o", "ProxyCommand=none", "-o", "ProxyJump=none",
        "-o", "ClearAllForwardings=yes", "-o", "ForwardAgent=no",
        "-o", "PermitLocalCommand=no", "-o", "CanonicalizeHostname=no",
        "-o", "ConnectTimeout=10", "-i", str(root / IDENTITY),
        "-p", str(port), "-s", f"{user}@{ip}", "sftp",
    )
    return repository, command
