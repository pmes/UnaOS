#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# std's own net tests, which are unit tests inside library/std/src, as one program that runs on UnaOS.
#
#   unaos/std/net-tests.sh <out-dir made by lay.sh> <work folder, made anew> [aarch64]
#
# Prints where the program is. Put it in /apps/ and start it: its last line counts passed, failed and ignored. It needs
# threads and all twelve socket calls, and the network only inside the machine. `--test-threads=1` runs one at a time.
#
# The files are taken as they are; what they call crate:: is std. Two changes: one line reaches into a private field, and
# of sys/net's two tests the second is about a constant that UnaOS's file does not have.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
[ "$#" -ge 2 ] && [ -d "$1/toolchain" ] || { echo "usage: $0 <out-dir made by lay.sh> <work folder> [aarch64]" >&2; exit 2; }
t="$(cd "$1" && pwd)/toolchain"
lib="$t/lib/rustlib/src/rust/library"
src="$lib/std/src"
[ ! -e "$2" ] || { echo "net-tests.sh: $2 exists; name a new folder" >&2; exit 1; }
mkdir -p "$2/.cargo" "$2/src/net/connection"
w="$(cd "$2" && pwd)"

for f in tcp udp socket_addr ip_addr; do cp "$src/net/$f/tests.rs" "$w/src/net/$f.rs"; done
cp "$src/net/tests.rs" "$w/src/net/tests.rs"
sed -i 's/udpsock\.0\.socket()\.as_raw()/crate::os::unaos::io::AsRawHandle::as_raw_handle(\&udpsock)/' "$w/src/net/udp.rs"
awk '/^\/\/ On non-Windows platforms, the maximum/ { exit } { print }' "$src/sys/net/connection/socket/tests.rs" \
    > "$w/src/net/connection/socket.rs"
cp "$lib/std/tests/common/mod.rs" "$w/src/test_helpers.rs"

cat > "$w/src/lib.rs" <<'RS'
#![cfg(test)]
#![allow(unused)]
#![feature(borrowed_buf_init, core_io_borrowed_buf, gethostname, io_error_uncategorized, ipv6_hop_limit, read_buf)]
#![feature(tcp_keepalive, tcp_linger)]
pub use std::{collections, env, ffi, fmt, io, mem, ops, os, ptr, slice, sync, thread, time};
mod net {
    pub use std::net::*;
    mod connection {
        use std::net::{SocketAddr, ToSocketAddrs};
        fn lookup_host(host: &str, port: u16) -> std::io::Result<impl Iterator<Item = SocketAddr>> {
            (host, port).to_socket_addrs()
        }
        mod socket;
    }
    mod ip_addr;
    mod socket_addr;
    mod tcp;
    pub mod tests;
    mod udp;
}
mod test_helpers;
RS
cat > "$w/Cargo.toml" <<TOML
[workspace]
[package]
name = "net-tests"
version = "0.0.0"
edition = "2024"
[dev-dependencies]
rand = { path = "$(echo "$lib"/vendor/rand-0.*)", default-features = false, features = ["alloc"] }
rand_xorshift = { path = "$(echo "$lib"/vendor/rand_xorshift-0.*)" }
[patch.crates-io]
rand_core = { path = "$(echo "$lib"/vendor/rand_core-0.*)" }
TOML
cat > "$w/.cargo/config.toml" <<TOML
[build]
target = "$(cd "$here/.." && pwd)/${3:-x86_64}-unknown-unaos.json"
target-dir = "$w/target"
[unstable]
build-std = ["std", "panic_unwind", "test"]
json-target-spec = true
TOML
cd "$w"
RUSTC="$t/bin/rustc" "$t/bin/cargo" test --lib --release --offline --no-run 2>&1 | tee build.log
cp "$(awk '/Executable/ { gsub(/[()]/, "", $NF); print $NF }' build.log)" net-tests.ELF
echo "$w/net-tests.ELF"
