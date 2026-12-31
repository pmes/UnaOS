#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# Makes the lists of unaos/cargo/lists/ with rustc-list.py, each with the command line, the variables and
# the steps after the link that unaos/arroyo uses.
#
#   unaos/cargo/lists.sh <work-dir> all | <name>...
#
# A list has to be made again only when unaos/crates/user-rustc-list says that an input of it changed. The
# crates have to be on this machine, since nothing is fetched. A list that cannot be made stays as it is.
set -euo pipefail
U=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
[ $# -ge 2 ] || { sed -n '5,11s/^# \{0,1\}//p' "$0"; exit 2; }
WORK=$1; shift; WANTED=" $* "; FAILED=
mkdir -p "$WORK"; WORK=$(cd "$WORK" && pwd)

# What of unaos/arroyo is needed is taken from it as it stands, so that no feature set is written down twice.
piece() { sed -n "$1" "$U/arroyo"; }
eval "$(piece '/^_sha_base=/,/^export UNAOS_GIT_SHA=/p')"
# The features that a line of scripts/image-line*.env turns on; without a name, those of no line.
features() (
    set -a
    UNAOS_WIFI_FW_PATH=. UNAOS_MT7925_FW_PATH=.
    [ -z "$1" ] || . "$U/scripts/$1"
    set +a
    cd "$U/.." && bash "$U/arroyo" state 2>/dev/null | sed -n 's/\x1b\[[0-9;]*m//g; s/.*kernel features: //p'
)
arm_features() { ( eval "$(piece '/^arm_features() {/,/^}/p')"; KERNEL_FEATURES="--features $1"; arm_features ); }
# esp_jetson adds these to every build for the Jetson.
jetson_features() {
    local f="$1" more
    for more in tegra tegrasmp apsrun bsptick bsprun sdmmc; do
        case ",$f," in *",$more,"*) ;; *) f="$f,$more" ;; esac
    done
    arm_features "$f"
}
pi_features() (
    # shellcheck disable=SC1090
    [ -z "$1" ] || . "$U/scripts/$1"
    # shellcheck disable=SC2034
    COLOR_YELLOW= COLOR_RED= COLOR_RESET= COLOR_CYAN= COLOR_GREEN=
    eval "f() { $(piece '/^    local K8_FEATS=/,/kernel features: \${K8_FEATS}/p'); }; f" | sed -n 's/.*kernel features: /--features /p'
)

# make <name> <crate> <image line, or - > <RUSTFLAGS, or empty> [argument of rustc-list.py]...
make() {
    local name=$1 crate=$2 line=$3 flags=$4; shift 4
    case $WANTED in *" all "* | *" $name "*) ;; *) return 0 ;; esac
    rm -rf "$WORK/one"
    echo "== $name"
    if (
        [ "$line" = - ] || { set -a; UNAOS_WIFI_FW_PATH=. UNAOS_MT7925_FW_PATH=.; . "$U/scripts/$line"; set +a; }
        [ -z "$flags" ] && unset RUSTFLAGS || export RUSTFLAGS="$flags"
        unset UNAOS_WIFI_FW_PATH UNAOS_MT7925_FW_PATH # where the maker has firmware, for the media
        python3 "$U/cargo/rustc-list.py" make "$WORK/one.list" "$WORK/one" "$U/crates/$crate" "$@"
    ) >"$WORK/$name.log" 2>&1 </dev/null; then
        mv "$WORK/one.list" "$U/cargo/lists/$name.list"
        grep '^# [0-9]* rustc\|^# cargo made\|^# then came' "$U/cargo/lists/$name.list"
    else
        FAILED="$FAILED $name"
        echo "not made, see $WORK/$name.log"
        tail -n 3 "$WORK/$name.log"
    fi
    rm -rf "$WORK/one"
}

STD=(-Z build-std=core,compiler_builtins,alloc -Z build-std-features=compiler-builtins-mem)
JSON=(-Z json-target-spec)
FP=$(piece 's/^KERNEL_FP_RUSTFLAGS="\(.*\)"$/\1/p')
B=$U/crates/user-blob/user-blob.ld

# The blobs come first: some kernels have user_blob.bin in them.
make user-blob user-blob - "-C link-arg=-T$B" "${JSON[@]}" --then=text:user_blob:unaos/target/user_blob.bin \
    --then=text:owner_blob:unaos/target/owner_blob.bin --then=text:imp_blob:unaos/target/imp_blob.bin \
    --then=text:midden_blob:unaos/target/midden_blob.bin

x86() { # <name> <image line, or - >
    # shellcheck disable=SC2046
    make "$1" kernel "$2" "$FP" --target "$U/x86_64-unaos.json" "${STD[@]}" "${JSON[@]}" \
        --features "$(features "${2#-}")" --then=symbols:unaos_kernel:kernel.syms
}
x86 kernel-x86_64 -
x86 kernel-x86_64-line image-line.env
x86 kernel-zenbook-line image-line-zenbook.env
arm() { # <name> <image line, or - > <--features ...>
    # shellcheck disable=SC2086
    make "$1" kernel "$2" "" --target "$U/aarch64-unaos.json" "${STD[@]}" "${JSON[@]}" $3 \
        --then=symbols:unaos_kernel:kernel-aarch64.syms
}
arm kernel-aarch64 - "$(arm_features "$(features '')")"
arm kernel-jetson - "$(jetson_features "$(features '')")"
arm kernel-jetson-line image-line-orin.env "$(jetson_features "$(features image-line-orin.env)")"
pi() { # <name> <image line, or - >
    # shellcheck disable=SC2046
    make "$1" kernel "$2" "-C link-arg=-T$U/crates/kernel/pi-baremetal.ld" --target "$U/aarch64-base.json" \
        "${STD[@]}" "${JSON[@]}" $(pi_features "${2#-}") --then=flat:unaos_kernel:kernel8/kernel8.img
}
pi kernel-pi4 -
pi kernel-pi4-line image-line-pi.env

make bootloader-x86_64 bootloader - "" --target x86_64-unknown-uefi "${STD[@]}"
make bootloader-x86_64-ivb bootloader - "" --target x86_64-unknown-uefi "${STD[@]}" --features unaos_ivb
make bootloader-aarch64 bootloader - "" --target aarch64-unknown-uefi "${STD[@]}"
make bootloader-aarch64-bootdiag bootloader - "" --target aarch64-unknown-uefi "${STD[@]}" --features bootdiag
make bootloader-aarch64-jb8lever bootloader - "" --target aarch64-unknown-uefi "${STD[@]}" --features jb8lever
make bootloader-aarch64-both bootloader - "" --target aarch64-unknown-uefi "${STD[@]}" --features bootdiag,jb8lever

# The programs of ring 3. The table has their linker arguments; user-holocron on x86_64 is not in it.
OLD_IFS=$IFS; IFS=$'\n'
# shellcheck disable=SC2207
ROWS=($(piece '/^USER_CHECK_MATRIX=(/,/^)/s/^  "\(.*\)"$/\1/p' | sed "s#\${WORKSPACE_DIR}#$U#g")
    "user-holocron x86_64 $U/x86_64-unknown-none.json $(piece '/^build_user_holocron_x86()/,/^}/s/^    RUSTFLAGS="\(.*\)" \\$/\1/p' | sed "s#\${WORKSPACE_DIR}#$U#g")")
IFS=$OLD_IFS
for row in "${ROWS[@]}"; do
    read -r crate arch target flags <<<"$row"
    NAME=$(tr a-z A-Z <<<"${crate#user-}")
    bin=${crate//-/_}
    args=("${JSON[@]}")
    [ "$target" = - ] || args+=(--target "$target")
    case $crate in user-lumen | user-net | user-diag) args+=(--features cryptocore) ;; esac
    if [ "$arch" = x86_64 ]; then out=$NAME-X86.ELF syms=APPS; else out=$NAME.ELF syms=APPS-ARM; fi
    steps=()
    # unaos/arroyo writes no symbols for these.
    case $crate-$arch in
        user-diag-x86_64 | user-abiprobe-x86_64 | user-elf-* | user-stat-aarch64 | user-vug-aarch64) ;;
        user-pulse-aarch64 | user-holocron-aarch64) ;;
        *) steps+=("--then=symbols:$bin:$syms/$NAME.syms") ;;
    esac
    [ $crate = user-elf ] && out=ELFHELLO.ELF
    steps+=("--then=strip:$bin:$out")
    case $crate in
        user-lumen | user-midden | user-una | user-aether | user-stria)
            steps+=("--then=resources:unaos/crates/$crate/res:$out") ;;
    esac
    case $crate in
        user-blob) ;;
        user-blob-x86)
            make user-blob-x86-x86_64 $crate - "$flags" "${args[@]}" "--then=text:$bin:hello.bin" ;;
        user-vug)
            for kind in "" pinlo:VUGC pinhi:VUGX kvug:VUGK; do
                f=${kind%:*} n=${kind#*:}; n=${n:-VUG}
                make "$crate${f:+-$f}-$arch" $crate - "$flags" "${args[@]}" ${f:+--features $f} \
                    "${steps[@]//VUG/$n}"
            done ;;
        *) make "$crate-$arch" "$crate" - "$flags" "${args[@]}" "${steps[@]}" ;;
    esac
done
if [ -n "$FAILED" ]; then echo "not made:$FAILED"; exit 1; fi
