"""Real restic tests; run only in the isolated disposable CI container."""
import hashlib
import json
import os
from pathlib import Path
import secrets
import subprocess
import socket
import time
import sys
import unittest

from runner import BASE, ENVIRONMENT, PACKAGE, PASSWORD, REPOSITORY, MAX_PACKAGE
from socket_server import SOCKET
from test_sftp_config import SftpConfigTest
from test_s3_config import S3ConfigTest
from test_retention import RetentionTest

MARKER = secrets.token_hex(48).encode("ascii")
PAYLOAD = json.dumps({
    "manifest": {"schema": 1, "selectionComplete": True},
    "payloads": [{"member": "personalIdentity", "base64": MARKER.decode("ascii")}],
}, separators=(",", ":")).encode("ascii")


def frame(data):
    digest = hashlib.sha256(data).hexdigest()
    return f"VREC1 {len(data)} {digest}\n".encode("ascii") + data


def restic(*arguments):
    return subprocess.run(
        [*BASE, *arguments], env=ENVIRONMENT, cwd="/tmp",
        stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL, timeout=90, check=False,
    )


def runner(data, *arguments):
    return subprocess.run(
        [sys.executable, "/app/runner.py", *arguments],
        input=data, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        timeout=210, check=False, env=ENVIRONMENT,
    )


def snapshots():
    result = restic("snapshots", "--json")
    if result.returncode:
        raise AssertionError("Synthetic snapshot listing failed")
    return json.loads(result.stdout)


class RecoveryTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if os.geteuid() == 0 or any(REPOSITORY.iterdir()) or PASSWORD.exists():
            raise AssertionError("Test requires a fresh unprivileged repository")
        os.umask(0o077)
        PASSWORD.write_text(secrets.token_hex(32) + "\n", encoding="ascii")
        if restic("init").returncode:
            raise AssertionError("Synthetic repository initialization failed")

    def test_backup_readback_and_wrong_password(self):
        result = runner(frame(PAYLOAD))
        self.assertEqual(result.returncode, 0)
        receipt = json.loads(result.stdout)
        self.assertTrue(receipt["readbackVerified"])
        self.assertEqual(receipt["sha256"], hashlib.sha256(PAYLOAD).hexdigest())
        self.assertEqual(receipt["bytes"], len(PAYLOAD))
        self.assertRegex(receipt["snapshotId"], r"^[0-9a-f]{64}$")
        dumped = restic("dump", receipt["snapshotId"], "/" + PACKAGE)
        self.assertEqual(dumped.returncode, 0)
        self.assertTrue(dumped.stdout == PAYLOAD)
        self.assertTrue(any(s["id"] == receipt["snapshotId"] for s in snapshots()))
        for path in REPOSITORY.rglob("*"):
            if path.is_file():
                self.assertNotIn(MARKER, path.read_bytes())

        original = PASSWORD.read_text(encoding="ascii")
        try:
            PASSWORD.write_text(secrets.token_hex(32) + "\n", encoding="ascii")
            self.assertNotEqual(restic("dump", receipt["snapshotId"], "/" + PACKAGE).returncode, 0)
            refused = runner(frame(PAYLOAD))
            self.assertNotEqual(refused.returncode, 0)
            self.assertFalse(refused.stdout)
        finally:
            PASSWORD.write_text(original, encoding="ascii")

    def test_private_socket_returns_verified_receipt_and_rejects_corruption(self):
        process = subprocess.Popen(
            [sys.executable, "/app/runner.py", "--serve"],
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL, env=ENVIRONMENT,
        )
        try:
            for _ in range(100):
                if SOCKET.exists():
                    break
                if process.poll() is not None:
                    self.fail("Synthetic socket runner exited")
                time.sleep(0.05)
            self.assertTrue(SOCKET.is_socket())
            self.assertEqual(SOCKET.stat().st_mode & 0o777, 0o600)

            def exchange(data):
                with socket.socket(socket.AF_UNIX) as client:
                    client.settimeout(210)
                    client.connect(str(SOCKET))
                    client.sendall(data)
                    client.shutdown(socket.SHUT_WR)
                    return client.makefile("rb").read(1025)

            before = snapshots()
            identity = json.loads(exchange(b"VPROBE1\n"))
            config = json.loads(restic("cat", "config").stdout)
            self.assertEqual(identity, {
                "schema": 1, "repositoryId": config["id"],
                "repositoryVersion": config["version"],
            })
            self.assertFalse(exchange(b"VPROBE1\nextra"))
            original = PASSWORD.read_text(encoding="ascii")
            try:
                PASSWORD.write_text(secrets.token_hex(32) + "\n", encoding="ascii")
                self.assertFalse(exchange(b"VPROBE1\n"))
            finally:
                PASSWORD.write_text(original, encoding="ascii")
            self.assertEqual(snapshots(), before)
            before = len(before)
            request_id = "a" * 32
            def bound_frame(repository_id):
                digest = hashlib.sha256(PAYLOAD).hexdigest()
                return f"VREC3 {len(PAYLOAD)} {digest} {repository_id} {request_id}\n".encode("ascii") + PAYLOAD

            self.assertFalse(exchange(frame(PAYLOAD)))
            wrong_id = "0" * 64 if config["id"] != "0" * 64 else "1" * 64
            self.assertFalse(exchange(bound_frame(wrong_id)))
            self.assertEqual(len(snapshots()), before)
            self.assertFalse(exchange(bound_frame(config["id"])[:-1]))
            discovery = f"VDISCOVER1 {config['id']} {request_id}\n".encode("ascii")
            self.assertEqual(json.loads(exchange(discovery))["status"], "missing")
            receipt = json.loads(exchange(bound_frame(config["id"])))
            self.assertEqual(receipt["repositoryId"], config["id"])
            self.assertTrue(receipt["readbackVerified"])
            self.assertEqual(receipt["sha256"], hashlib.sha256(PAYLOAD).hexdigest())
            self.assertEqual(len(snapshots()), before + 1)
            dumped = restic("dump", receipt["snapshotId"], "/" + PACKAGE)
            self.assertEqual(dumped.returncode, 0)
            self.assertTrue(dumped.stdout == PAYLOAD)
            def verification(repository_id, snapshot_id, digest, size):
                return f"VVERIFY1 {repository_id} {snapshot_id} {digest} {size}\n".encode("ascii")

            before = snapshots()
            valid = verification(config["id"], receipt["snapshotId"], receipt["sha256"], len(PAYLOAD))
            self.assertEqual(json.loads(exchange(valid)), receipt)
            read = valid.replace(b"VVERIFY1", b"VREAD1", 1)
            self.assertEqual(exchange(read), PAYLOAD)
            self.assertFalse(exchange(read + b"x"))
            wrong_read = read.replace(receipt["sha256"].encode("ascii"), b"0" * 64)
            self.assertFalse(exchange(wrong_read))
            original = PASSWORD.read_text(encoding="ascii")
            try:
                PASSWORD.write_text(secrets.token_hex(32) + "\n", encoding="ascii")
                self.assertFalse(exchange(read))
            finally:
                PASSWORD.write_text(original, encoding="ascii")
            self.assertFalse(exchange(valid + b"x"))
            self.assertFalse(exchange(verification(wrong_id, receipt["snapshotId"], receipt["sha256"], len(PAYLOAD))))
            self.assertFalse(exchange(verification(config["id"], receipt["snapshotId"], "0" * 64, len(PAYLOAD))))
            self.assertFalse(exchange(verification(config["id"], receipt["snapshotId"], receipt["sha256"], len(PAYLOAD) - 1)))
            self.assertFalse(exchange(verification(config["id"], "0" * 64, receipt["sha256"], len(PAYLOAD))))
            self.assertEqual(snapshots(), before)
            found = json.loads(exchange(discovery))
            self.assertEqual(found["status"], "found")
            self.assertEqual(found["snapshotId"], receipt["snapshotId"])
            self.assertFalse(exchange(discovery + b"x"))
            self.assertFalse(exchange(f"VDISCOVER1 {wrong_id} {request_id}\n".encode("ascii")))
            self.assertEqual(snapshots(), before)
            # Duplicate tag must never be treated as a unique candidate.
            time.sleep(1.1)
            duplicate = json.loads(exchange(bound_frame(config["id"])))
            self.assertNotEqual(duplicate["snapshotId"], receipt["snapshotId"])
            ambiguous = json.loads(exchange(discovery))
            self.assertEqual(ambiguous["status"], "ambiguous")
            self.assertIsNone(ambiguous["snapshotId"])
            before = snapshots()
            policy = f"VRETENTION1 {config['id']} 1 1 1\n".encode("ascii")
            plan = json.loads(exchange(policy))
            self.assertEqual(plan["repositoryId"], config["id"])
            self.assertIn(receipt["snapshotId"], plan["keepIds"])
            self.assertIn(duplicate["snapshotId"], plan["keepIds"])
            self.assertEqual(plan["outsidePolicyIds"], [])
            self.assertFalse(exchange(policy + b"x"))
            self.assertFalse(exchange(f"VRETENTION1 {wrong_id} 1 1 1\n".encode("ascii")))
            self.assertFalse(exchange(f"VRETENTION1 {config['id']} 366 1 1\n".encode("ascii")))
            self.assertEqual(snapshots(), before)
        finally:
            process.terminate()
            process.wait(timeout=10)

    def test_rejects_bad_frames_and_arguments_before_backup(self):
        before = snapshots()
        for data in [
            frame(PAYLOAD)[:-1],
            frame(PAYLOAD) + b"x",
            frame(PAYLOAD)[:-1] + b"!",
            f"VREC1 {MAX_PACKAGE + 1} {'0' * 64}\n".encode("ascii"),
            b"invalid\n",
        ]:
            result = runner(data)
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(result.stdout)
            self.assertNotIn(MARKER, result.stderr)
        result = runner(frame(PAYLOAD), "forget")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(snapshots(), before)


if __name__ == "__main__":
    unittest.main()
