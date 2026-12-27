"""Restic's fixed SFTP subprocess; never accepts arguments or uses a shell."""
import os
import sys

from sftp_config import load_sftp


def main():
    if len(sys.argv) != 1 or os.geteuid() == 0:
        raise ValueError()
    _, command = load_sftp()
    os.execve(command[0], command, {
        "PATH": "/usr/bin:/bin", "HOME": "/tmp", "LANG": "C.UTF-8",
    })


if __name__ == "__main__":
    try:
        main()
    except Exception:
        sys.exit(1)
