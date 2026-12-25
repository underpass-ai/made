#!/usr/bin/env bash
set -euo pipefail

if command -v protoc >/dev/null 2>&1; then
  protoc --version
  exit 0
fi

if command -v apt-get >/dev/null 2>&1; then
  export DEBIAN_FRONTEND=noninteractive
  SUDO=""
  if command -v sudo >/dev/null 2>&1; then
    SUDO="sudo"
  fi
  ${SUDO} apt-get update
  # The protos use proto3 `optional`, stable since protoc 3.15. Ubuntu 22.04,
  # where the Linux release binaries are linked, still packages 3.12: take the
  # version Ubuntu 24.04 packages from its own release there.
  CANDIDATE="$(apt-cache policy protobuf-compiler | awk '/Candidate:/ { print $2 }')"
  if dpkg --compare-versions "${CANDIDATE}" ge 3.15; then
    ${SUDO} apt-get install -y protobuf-compiler
  else
    case "$(uname -m)" in
      x86_64)
        ARCHIVE="protoc-21.12-linux-x86_64.zip"
        SHA256="3a4c1e5f2516c639d3079b1586e703fc7bcfa2136d58bda24d1d54f949c315e8"
        ;;
      aarch64)
        ARCHIVE="protoc-21.12-linux-aarch_64.zip"
        SHA256="2dd17f75d66a682640b136e31848da9fb2eefe68d55303baf8b32617374f6711"
        ;;
      *) echo "no pinned protoc for $(uname -m)" >&2; exit 1 ;;
    esac
    SCRATCH="$(mktemp -d)"
    trap 'rm -rf "${SCRATCH}"' EXIT
    curl --proto '=https' --tlsv1.2 -fsSL -o "${SCRATCH}/${ARCHIVE}" \
      "https://github.com/protocolbuffers/protobuf/releases/download/v21.12/${ARCHIVE}"
    echo "${SHA256}  ${SCRATCH}/${ARCHIVE}" | sha256sum --check --quiet
    ${SUDO} python3 -m zipfile -e "${SCRATCH}/${ARCHIVE}" /usr/local
    ${SUDO} chmod 0755 /usr/local/bin/protoc
    hash -r
  fi
elif command -v brew >/dev/null 2>&1; then
  brew install protobuf
elif command -v choco >/dev/null 2>&1; then
  choco install protoc --no-progress -y
  hash -r
else
  echo "protoc is required but apt-get, brew and choco are unavailable" >&2
  exit 1
fi

protoc --version
