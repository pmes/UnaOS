#!/bin/bash
# JPEG-CUT-PROGRESSIVE (SR1745): the decoder of two commits side by side. run.sh <repo> <old commit> <empty folder> <file.jpg>...
#   run.sh ~/UnaOS c14cf4ed8 /some/dir a.jpg b.jpg
# Prints what same.rs sorted (the corpus of pixel_core/tests/jpeg_same_pin.rs through both) and cuts.rs's tables (how much of the whole picture a file cut
# at each tenth shows, and every answer without an end marker). Builds offline from the repo's Cargo.lock; the new side is the repo's working tree.
set -e
R=$(realpath "$1"); OLD=$2; D=$(realpath "$3"); H=$(dirname "$(realpath "$0")"); shift 3; F=(); for f in "$@"; do F+=("$(realpath "$f")"); done
M=$R/unaos/libs/media; mkdir -p "$D"/{old/src,new/src,src/bin}
git -C "$R" archive "$OLD" unaos/libs/media/pixel_core/src | tar x -C "$D/old/src" --strip-components=5
cp -r "$M"/pixel_core/src/. "$D/new/src/"; cp "$M/pixel_core/tests/common/jpeg_synth.rs" "$D/src/"; cp "$H/same.rs" "$D/src/bin/"; cp "$H/cuts.rs" "$D/src/main.rs"; cp "$R/Cargo.lock" "$D/"
for s in old:pixel_core new:pixel_new; do sed -e "s/name = \"pixel_core\"/name = \"${s#*:}\"/" -e "s#path = \"../#path = \"$M/#" -e '/^\[dev-dependencies\]/,$d' "$M/pixel_core/Cargo.toml" > "$D/${s%:*}/Cargo.toml"; done
cat > "$D/Cargo.toml" <<T
[package]
name = "pj"
version = "0.1.0"
edition = "2024"
default-run = "pj"
[workspace]
members = [".", "old", "new"]
[dependencies]
pixel_core = { path = "old" }
pixel_new = { path = "new" }
image = { version = "=0.25.10", default-features = false, features = ["jpeg"] }
T
cd "$D"; cargo run --release --offline --bin same; cargo run --release --offline --bin pj -- "${F[@]}"
