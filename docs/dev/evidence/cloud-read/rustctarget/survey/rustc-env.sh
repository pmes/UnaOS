# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# What the Rust project's bootstrap gives cargo for the compiler's own crates, for a build of them without bootstrap.
# Without these the crates compile and the compiler is a different one: with an older trait solver, for one.
# The list is bootstrap's own, from what `x.py build -vv --stage 2 compiler/rustc --host x86_64-unknown-unaos` prints. The values are the
# released nightly's; BUILD-1.md, section 5, has each and what is left out.
#
#   src=<the tree that unaos/rustc/lay.sh laid> arch=<x86_64 | aarch64> . rustc-env.sh
#   cargo build --release "${rustc_args[@]}" --features max_level_info -p rustc-main ...
: "${src:?}" "${arch:?}"
rustc_hash="$(cat "$src/git-commit-hash")"
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS RUSTUP_TOOLCHAIN
export RUSTC_BOOTSTRAP=1
# rustc_cargo_env
export CFG_RELEASE="$(cat "$src/src/version")-nightly" CFG_RELEASE_CHANNEL=nightly
export CFG_VERSION="$(cat "$src/version")"      # bootstrap adds " (built from a source tarball)"; the nightly does not have it
export CFG_VER_HASH="$rustc_hash" CFG_VER_DATE="$(sed -n 3p "$src/git-commit-info")"
export CFG_DEFAULT_NEXT_SOLVER_GLOBALLY=1 CFG_DEFAULT_POLONIUS_NEXT=1
export CFG_COMPILER_HOST_TRIPLE="$arch-unknown-unaos" CFG_LIBDIR_RELATIVE=lib CFG_DEFAULT_CODEGEN_BACKEND=llvm
# builder/cargo.rs
export CFG_COMPILER_BUILD_TRIPLE=x86_64-unknown-linux-gnu RUSTC_INSTALL_BINDIR=bin REAL_LIBRARY_PATH_VAR=LD_LIBRARY_PATH
export CFG_VIRTUAL_RUST_SOURCE_BASE_DIR="/rustc/$rustc_hash" CFG_VIRTUAL_RUSTC_DEV_SOURCE_BASE_DIR="/rustc-dev/$rustc_hash"
export __CARGO_RUSTC_BOOTSTRAP_WS_REMAP="/rustc-dev/$rustc_hash"
export RUSTFLAGS="-Zon-broken-pipe=kill" CARGO_INCREMENTAL=0
export CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=false CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=false
rustc_args=(-Ztrim-paths --config "profile.release.trim-paths='all'")
