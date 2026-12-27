"""End-to-end actual Rust admin job to encrypted Restic, disposable CI only."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time

from runner import ENVIRONMENT, PACKAGE
from socket_server import SOCKET
from test_runner import RecoveryTest, restic, snapshots


def main():
    RecoveryTest.setUpClass()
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
                raise RuntimeError("Synthetic runner exited")
            time.sleep(0.05)
        if not SOCKET.is_socket():
            raise RuntimeError("Synthetic runner socket absent")
        result = subprocess.run(
            ["/app/vision-test", "--ignored", "--exact",
             "router_tests::recovery::recovery_real_runner_admin_end_to_end"],
            env={**ENVIRONMENT, "VISION_RECOVERY_TEST_ISOLATED": "1",
                 "VISION_RECOVERY_RESTORE_BUDGET_MIB": "256"},
            timeout=110, check=False, stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )
        if result.returncode or b"1 passed; 0 failed" not in result.stdout:
            # All data in this fixture is synthetic. Preserve diagnostic output.
            sys.stdout.buffer.write(result.stdout)
            raise RuntimeError("Rust end-to-end backup failed")
        journal = json.loads(Path(
            "/tmp/vision-recovery-integration/recovery-jobs.json"
        ).read_text())
        receipt = journal["jobs"][0]["receipt"]
        stored = snapshots()
        if len(stored) != 1 or stored[0]["id"] != receipt["snapshotId"]:
            raise RuntimeError("Duplicate or missing snapshot")
        dumped = restic("dump", receipt["snapshotId"], "/" + PACKAGE)
        if dumped.returncode or hashlib.sha256(dumped.stdout).hexdigest() != receipt["sha256"]:
            raise RuntimeError("Independent readback mismatch")
        manifest = json.loads(dumped.stdout)["manifest"]
        if not manifest["selectionComplete"] or manifest["sources"] != ["personalMemory"]:
            raise RuntimeError("Invalid recovered fixture manifest")
        print("Real Rust administrator -> Unix -> encrypted Restic -> durable receipt: OK")
        print("Real Rust administrator -> exact Restic readback -> isolated extraction: OK")
    finally:
        process.terminate()
        process.wait(timeout=10)


if __name__ == "__main__":
    main()
