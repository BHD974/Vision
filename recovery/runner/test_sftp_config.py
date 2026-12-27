"""Offline SFTP provisioning tests; no connections or real secrets."""
import json
import os
from pathlib import Path
import tempfile
import unittest

from sftp_config import CONFIG, IDENTITY, KNOWN_HOSTS, load_sftp


class SftpConfigTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.config = {
            "ip": "192.0.2.10", "port": 2222, "user": "backup", "path": "/repo/vision",
        }
        self.write(CONFIG, json.dumps(self.config))
        self.write(IDENTITY, "synthetic-not-an-actual-private-key")
        self.write(KNOWN_HOSTS, "[192.0.2.10]:2222 ssh-ed25519 YWJj\n")

    def write(self, name, value):
        path = self.root / name
        path.write_text(value, encoding="ascii")
        path.chmod(0o600)

    def test_fixed_repository_and_ssh_arguments(self):
        repo, command = load_sftp(self.root)
        self.assertEqual(repo, "sftp://backup@192.0.2.10:2222//repo/vision")
        self.assertEqual(command[0:3], ("/usr/bin/ssh", "-F", "/dev/null"))
        self.assertEqual(command[-3:], ("-s", "backup@192.0.2.10", "sftp"))
        for option in (
            "StrictHostKeyChecking=yes", "BatchMode=yes", "ProxyCommand=none",
            "IdentityAgent=none", "ClearAllForwardings=yes",
        ):
            self.assertIn(option, command)

    def test_rejects_untrusted_endpoint_and_command_fields(self):
        for changes in (
            {"ip": "example.invalid"}, {"ip": "169.254.169.254"},
            {"ip": "127.0.0.1"}, {"port": True}, {"port": 0},
            {"user": "-oProxyCommand=bad"}, {"path": "/repo/../other"},
            {"path": "/repo/with space"}, {"command": "ignored"},
        ):
            self.write(CONFIG, json.dumps({**self.config, **changes}))
            with self.assertRaises((ValueError, OSError)):
                load_sftp(self.root)

    def test_rejects_wrong_host_and_unsafe_secret(self):
        for value in ("* ssh-ed25519 YWJj", "192.0.2.10 ssh-ed25519 YWJj",
                      "[192.0.2.10]:2222 ssh-rsa YWJj"):
            self.write(KNOWN_HOSTS, value)
            with self.assertRaises(ValueError):
                load_sftp(self.root)
        self.write(KNOWN_HOSTS, "[192.0.2.10]:2222 ssh-ed25519 YWJj")
        (self.root / IDENTITY).chmod(0o644)
        with self.assertRaises(ValueError):
            load_sftp(self.root)
        (self.root / IDENTITY).unlink()
        os.symlink(self.root / CONFIG, self.root / IDENTITY)
        with self.assertRaises(ValueError):
            load_sftp(self.root)
