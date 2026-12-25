#!/usr/bin/env python3
"""Refuse a Linux release binary that needs a newer glibc than MADE supports.

The dynamic loader refuses to start a program that names a glibc symbol
version the system does not have, even one it never calls. A binary linked on
a newer build host picks such versions up silently: 0.12.1 was linked on
Ubuntu 24.04, asked for GLIBC_2.39 and could not start on Ubuntu 22.04.
"""

from __future__ import annotations

import pathlib
import re
import sys

# Red Hat Enterprise Linux 9 and Amazon Linux 2023; Debian 12 has 2.36 and
# Ubuntu 22.04 has 2.35. docs/operations/support-matrix.md says the same.
SUPPORTED = (2, 34)

# Symbol versions are NUL-terminated entries of the ELF dynamic string table.
VERSION = re.compile(rb"(?<=\x00)GLIBC_(\d+)\.(\d+)(?:\.\d+)?(?=\x00)")


def required(binary: bytes) -> tuple[int, int]:
    if not binary.startswith(b"\x7fELF"):
        raise SystemExit("glibc floor: not an ELF binary")
    versions = [(int(major), int(minor)) for major, minor in VERSION.findall(binary)]
    if not versions:
        raise SystemExit("glibc floor: the binary names no glibc version; is it dynamically linked?")
    return max(versions)


def self_test() -> None:
    old = b"\x7fELF\x00GLIBC_2.17\x00GLIBC_2.2.5\x00GLIBC_2.34\x00"
    assert required(old) == (2, 34)
    assert required(old + b"GLIBC_2.39\x00") == (2, 39)
    # A mention in program text is not a requirement.
    assert required(old + b"needs GLIBC_2.99 or so\x00") == (2, 34)
    print("glibc floor self-test passed")


def main() -> None:
    if sys.argv[1:] == ["--self-test"]:
        self_test()
        return
    if not sys.argv[1:]:
        raise SystemExit("usage: linux-glibc-floor.py --self-test | <binary>...")
    supported = "{}.{}".format(*SUPPORTED)
    for name in sys.argv[1:]:
        needs = required(pathlib.Path(name).read_bytes())
        found = "{}.{}".format(*needs)
        if needs > SUPPORTED:
            raise SystemExit(
                f"glibc floor: {name} needs glibc {found}, but MADE supports {supported}; "
                "link it on an older system"
            )
        print(f"glibc floor: {name} needs glibc {found} (supported from {supported})")


if __name__ == "__main__":
    main()
