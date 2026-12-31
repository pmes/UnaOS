#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# Build check.rs with a socket2 made by lay.sh: a program for UnaOS that says what works. Fetches nothing.
#
#   unaos/socket2/check.sh <socket2 made by lay.sh> <x86_64|aarch64> <work-dir>     # CARGO, RUSTC: std/lay.sh's
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
[ "$#" -eq 3 ] || { echo "usage: $0 <socket2 made by lay.sh> <x86_64|aarch64> <work-dir>" >&2; exit 2; }
crate="$(cd "$1" && pwd)"
[ -f "$crate/src/sys/unaos.rs" ] || { echo "check.sh: $1 has no UnaOS in it" >&2; exit 1; }
mkdir -p "$3/socket2-check"
cd "$3/socket2-check"
# socket2 asks crates.io for unaos-abi, as any crate would. cargo's own lock wants the same two lines.
cat > Cargo.toml <<TOML
[package]
name = "socket2-check"
version = "0.0.0"
edition = "2024"
[workspace]
[[bin]]
name = "socket2-check"
path = "$here/check.rs"
[features]
default = ["all"]
all = ["socket2/all"]
[dependencies]
socket2 = "0.6"
[patch.crates-io]
socket2 = { path = "$crate" }
unaos-abi = { path = "$here/../std/library/unaos-abi" }
TOML
CARGO_TARGET_DIR=target "${CARGO:-cargo}" build --release --offline -Zbuild-std=std,panic_abort -Zjson-target-spec \
    --target "$here/../$2-unknown-unaos.json"
ls "$PWD/target/$2-unknown-unaos/release/"socket2-check*
