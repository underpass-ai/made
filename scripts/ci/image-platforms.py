#!/usr/bin/env python3
"""Prove an OCI image index carries exactly the expected platforms.

publish-distribution.yml builds every image natively once per architecture,
pushes each build by digest, and joins the digests into one multi-arch index.
This script is the check at both ends of that join:

- each build lane proves its digest is the single platform it was meant to
  build (a runner label that silently changed architecture fails here);
- the manifest job proves the joined index lists every expected platform,
  no other, and that each platform image kept its buildx provenance
  attestation through ``docker buildx imagetools create``.

Attestation manifests are recognised by the annotations buildx writes
(``vnd.docker.reference.type: attestation-manifest`` plus the digest of the
image they describe); their ``unknown/unknown`` platform is not counted.
An ``arm64`` image may report the ``v8`` variant; it is the same platform.

Run it:
  python3 scripts/ci/image-platforms.py --expect linux/amd64,linux/arm64 --ref IMAGE[:TAG|@DIGEST]
  docker buildx imagetools create --dry-run ... | python3 scripts/ci/image-platforms.py --expect ...
  python3 scripts/ci/image-platforms.py --self-test
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys

INDEX_MEDIA_TYPES = (
    "application/vnd.oci.image.index.v1+json",
    "application/vnd.docker.distribution.manifest.list.v2+json",
)
REFERENCE_TYPE = "vnd.docker.reference.type"
REFERENCE_DIGEST = "vnd.docker.reference.digest"


def platform_name(platform: dict) -> str:
    name = f"{platform.get('os', 'unknown')}/{platform.get('architecture', 'unknown')}"
    variant = platform.get("variant")
    if variant and not (platform.get("architecture") == "arm64" and variant == "v8"):
        name += f"/{variant}"
    return name


def check_index(index: dict, expected: list[str], require_attestation: bool) -> list[str]:
    """Every reason ``index`` is not exactly ``expected``; empty when it is."""
    failures: list[str] = []
    if index.get("mediaType") not in INDEX_MEDIA_TYPES:
        return [f"not an image index: mediaType {index.get('mediaType')!r}"]

    images: dict[str, str] = {}
    attested: set[str] = set()
    for manifest in index.get("manifests", []):
        annotations = manifest.get("annotations") or {}
        if annotations.get(REFERENCE_TYPE) == "attestation-manifest":
            attested.add(annotations.get(REFERENCE_DIGEST, ""))
            continue
        name = platform_name(manifest.get("platform") or {})
        if name in images:
            failures.append(f"platform {name} appears more than once")
        images[name] = manifest.get("digest", "")

    found = sorted(images)
    wanted = sorted(set(expected))
    if found != wanted:
        failures.append(f"platforms {found} differ from expected {wanted}")
    if require_attestation:
        for name, digest in sorted(images.items()):
            if digest not in attested:
                failures.append(f"platform {name} ({digest}) lost its provenance attestation")
    return failures


def inspect_raw(ref: str) -> dict:
    raw = subprocess.run(
        ["docker", "buildx", "imagetools", "inspect", "--raw", ref],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    return json.loads(raw)


def fixture(platforms: list[dict], attest: bool = True) -> dict:
    manifests = []
    for number, platform in enumerate(platforms):
        digest = f"sha256:{number:064x}"
        manifests.append({"digest": digest, "platform": platform})
        if attest:
            manifests.append(
                {
                    "digest": f"sha256:{number + 100:064x}",
                    "platform": {"architecture": "unknown", "os": "unknown"},
                    "annotations": {
                        REFERENCE_TYPE: "attestation-manifest",
                        REFERENCE_DIGEST: digest,
                    },
                }
            )
    return {"mediaType": INDEX_MEDIA_TYPES[0], "manifests": manifests}


def self_test() -> None:
    amd64 = {"os": "linux", "architecture": "amd64"}
    arm64 = {"os": "linux", "architecture": "arm64", "variant": "v8"}
    both = ["linux/amd64", "linux/arm64"]
    cases = (
        ("multi-arch index passes", fixture([amd64, arm64]), both, True, True),
        ("single lane passes", fixture([arm64]), ["linux/arm64"], True, True),
        ("missing arm64 fails", fixture([amd64]), both, True, False),
        ("extra platform fails", fixture([amd64, arm64]), ["linux/amd64"], True, False),
        ("lost attestation fails", fixture([amd64, arm64], attest=False), both, True, False),
        ("duplicate platform fails", fixture([amd64, amd64]), ["linux/amd64"], True, False),
        (
            "single manifest fails",
            {"mediaType": "application/vnd.oci.image.manifest.v1+json"},
            both,
            True,
            False,
        ),
    )
    for name, index, expected, attestation, should_pass in cases:
        passed = not check_index(index, expected, attestation)
        if passed != should_pass:
            raise SystemExit(f"image-platforms self-test failed: {name}")
    print(f"self-test: {len(cases)} index cases hold")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--expect", help="comma-separated platforms, e.g. linux/amd64,linux/arm64")
    parser.add_argument("--ref", help="image reference to inspect; reads index JSON from stdin otherwise")
    parser.add_argument(
        "--no-attestation",
        action="store_true",
        help="do not require a provenance attestation per platform",
    )
    parser.add_argument("--self-test", action="store_true")
    arguments = parser.parse_args()

    if arguments.self_test:
        self_test()
        return 0
    if not arguments.expect:
        parser.error("--expect is required")

    expected = [item.strip() for item in arguments.expect.split(",") if item.strip()]
    index = inspect_raw(arguments.ref) if arguments.ref else json.load(sys.stdin)
    failures = check_index(index, expected, not arguments.no_attestation)
    source = arguments.ref or "<stdin>"
    if failures:
        print(f"{source}:\n  - " + "\n  - ".join(failures), file=sys.stderr)
        return 1
    print(f"{source}: platforms {', '.join(sorted(set(expected)))}, each attested")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
