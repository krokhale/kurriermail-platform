#!/usr/bin/env python3
"""Explicit local DAV provisioning; keep passwords out of argv and shell history."""
import argparse
import getpass
import subprocess

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("binary")
sub = parser.add_subparsers(dest="command", required=True)
init = sub.add_parser("init")
init.add_argument("login")
grant = sub.add_parser("grant")
grant.add_argument("owner")
grant.add_argument("collection")
grant.add_argument("member")
grant.add_argument("mode", choices=["read", "write", "revoke"])
args = parser.parse_args()
command = [args.binary, "dav-init", args.login] if args.command == "init" else [args.binary, "dav-grant", args.owner, args.collection, args.member, args.mode]
password = getpass.getpass("Synthetic account/owner password: ")
subprocess.run(command, input=password + "\n", text=True, check=True)
