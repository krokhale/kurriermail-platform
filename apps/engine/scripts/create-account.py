#!/usr/bin/env python3
"""Create a local synthetic account without putting its password in argv/history."""
import getpass
import subprocess
import sys

if len(sys.argv) != 3:
    raise SystemExit("usage: create-account.py PATH_TO_BINARY USER@EXAMPLE.TEST")
password = getpass.getpass("Synthetic account password (16–256 bytes): ")
subprocess.run([sys.argv[1], "create-account", sys.argv[2]], input=password + "\n", text=True, check=True)
