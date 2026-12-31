#!/bin/sh
# CTCORE (SR60) oracle: build OpenSSL (3.5 or later: ML-KEM, X25519MLKEM768) for tests/m11_hybrid.rs; TAG is the newest
# stable release, the names keep the 35 they began with. Static `apps/openssl` only (no docs/tests/shared libs, ~3 min on 3 cores, ~400 MB while building).
#   sh build_openssl35.sh [DEST]      DEST defaults to <repo>/target/openssl35 (gitignored, removed with target/)
# then run the test with OPENSSL35=<DEST>/apps/openssl (or leave DEST at the default, which the test finds).
set -e
TAG=openssl-4.1.1
COMMIT=e6d19b7ea82019f3b12f1dc6c291e4d7bda36e39   # what the tag named on 2026-12-30; another one is not built
HERE="$(cd "$(dirname "$0")" && pwd)"
DEST="${1:-$HERE/../../../../../../target/openssl35}"
if [ ! -d "$DEST/.git" ]; then git clone -q --depth 1 --branch "$TAG" https://github.com/openssl/openssl.git "$DEST"; fi
cd "$DEST"
[ "$(git rev-parse HEAD)" = "$COMMIT" ] || { echo "openssl: $DEST is at $(git rev-parse HEAD), $TAG is pinned at $COMMIT" >&2; exit 1; }
[ -z "$(git status --porcelain --untracked-files=no)" ] || { echo "openssl: $DEST has changed files" >&2; exit 1; }
[ -f Makefile ] || ./Configure no-docs no-tests no-shared >/dev/null
make -j"$(nproc)" build_programs >/dev/null
./apps/openssl version
