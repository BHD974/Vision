"""Closed S3-compatible HTTPS provisioning; no client-supplied URL or credentials."""
import ipaddress
import json
import os
from pathlib import Path
import re
import ssl
import stat

from sftp_config import private_file, unique_object

SECRETS = Path("/run/secrets")
CONFIG = "vision_s3.json"
CREDENTIALS = "vision_s3_credentials"
CA = "vision_s3_ca.pem"


def load_s3(root=SECRETS):
    directory = root.lstat()
    if (
        not stat.S_ISDIR(directory.st_mode)
        or directory.st_uid != os.geteuid()
        or directory.st_mode & 0o077
    ):
        raise ValueError()
    config = json.loads(
        private_file(root / CONFIG, 4096), object_pairs_hook=unique_object,
    )
    if not isinstance(config, dict) or set(config) != {
        "ip", "port", "bucket", "prefix", "region",
    }:
        raise ValueError()
    ip, port = config["ip"], config["port"]
    bucket, prefix, region = config["bucket"], config["prefix"], config["region"]
    if not isinstance(ip, str):
        raise ValueError()
    address = ipaddress.IPv4Address(ip)
    if (
        address.is_unspecified or address.is_multicast or address.is_link_local
        or address.is_loopback or address.is_reserved
        or type(port) is not int or not 1 <= port <= 65535
        or not isinstance(bucket, str)
        or not re.fullmatch(r"[a-z0-9][a-z0-9-]{1,61}[a-z0-9]", bucket)
        or not isinstance(prefix, str) or len(prefix) > 240
        or not re.fullmatch(r"[a-zA-Z0-9_.-]+(?:/[a-zA-Z0-9_.-]+)*", prefix)
        or any(part in (".", "..") for part in prefix.split("/"))
        or not isinstance(region, str)
        or not re.fullmatch(r"[a-z0-9][a-z0-9-]{0,62}", region)
    ):
        raise ValueError()
    credentials = private_file(root / CREDENTIALS, 4096)
    if not re.fullmatch(
        rb"\[default\]\naws_access_key_id=[A-Za-z0-9_-]{3,128}\n"
        rb"aws_secret_access_key=[A-Za-z0-9+/=_-]{8,256}\n?",
        credentials,
    ):
        raise ValueError()
    certificate = private_file(root / CA, 65536)
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    context.load_verify_locations(cadata=certificate.decode("ascii"))
    repository = f"s3:https://{ip}:{port}/{bucket}/{prefix}"
    options = (
        "--cacert", str(root / CA),
        "-o", "s3.bucket-lookup=path",
        "-o", f"s3.region={region}",
    )
    environment = {
        "AWS_SHARED_CREDENTIALS_FILE": str(root / CREDENTIALS),
        "AWS_PROFILE": "default",
        "AWS_EC2_METADATA_DISABLED": "true",
    }
    return repository, options, environment
