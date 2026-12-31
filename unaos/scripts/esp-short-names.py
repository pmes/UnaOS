#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# SR11003: the installer copies the boot partition file by file and can write only 8.3 names (install/fat32.rs `format_83`);
# one longer name stops an install after the partition table is written. Until that is cured no card is built with such a name.
# usage: esp-short-names.py [--skip NAME]... TREE...      exit 0 = every name fits, 1 = names that do not, 2 = no tree
import os, sys, tempfile

GOOD = set("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-~!#$%&()@^{}")


def fits(name):
    base, dot, ext = name.rpartition(".")
    if not dot:
        base, ext = name, ""
    return 0 < len(base) <= 8 and len(ext) <= 3 and set(base + ext) <= GOOD


def long_names(tree, skip):
    out = []
    for d, dirs, files in os.walk(tree):
        if d == tree:
            dirs[:] = [n for n in dirs if n.lower() not in skip]
            files = [n for n in files if n.lower() not in skip]
        out += [os.path.relpath(os.path.join(d, n), tree) for n in dirs + files if not fits(n)]
    return sorted(out)


def selftest():
    with tempfile.TemporaryDirectory() as t:
        for p in ("EFI/BOOT/BOOTX64.EFI", "kernel.elf", "LIB/stdnoreturn.h"):
            os.makedirs(os.path.dirname(os.path.join(t, p)) or t, exist_ok=True)
            open(os.path.join(t, p), "w").close()
        assert long_names(t, {"lib"}) == []
        assert long_names(t, set()) == ["LIB/stdnoreturn.h"]
        os.makedirs(os.path.join(t, "FIRMWARE"))
        open(os.path.join(t, "FIRMWARE/ucode29_mimo.fw"), "w").close()
        assert long_names(t, {"lib"}) == ["FIRMWARE/ucode29_mimo.fw"]
    assert not fits("a.b.c") and not fits("TESTS.HEAVY") and fits("TESTS.LIST"[:9]) and not fits(".x")
    print("esp-short-names: selftest -> PASS")


def main(a):
    if a == ["--selftest"]:
        return selftest()
    skip, trees = set(), []
    while a:
        x = a.pop(0)
        skip.add(a.pop(0).lower()) if x == "--skip" else trees.append(x)
    trees = [t for t in trees if os.path.isdir(t)]
    if not trees:
        print("esp-short-names: no tree to read -> NO VERDICT")
        return 2
    bad = [n for t in trees for n in long_names(t, skip)]
    for n in bad:
        print("  long name on the boot partition: " + n)
    print("esp-short-names: trees=%d long=%d -> %s" % (len(trees), len(bad), "FAIL (SR11003: an install from this card would stop half way)" if bad else "PASS"))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
