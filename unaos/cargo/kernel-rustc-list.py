#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
"""The rustc command lines that cargo runs for a kernel, as a plain list.

This is NOT a build system. It has one purpose: the first compile of the kernel on UnaOS by rustc
alone, before cargo runs there. On that day this file and the lists go. The kernel is built by
unaos/arroyo, with cargo.

    kernel-rustc-list.py make <out-list> <work-dir> <target.json> [cargo argument]...
        Build the kernel with cargo, offline and one crate at a time, in <work-dir> (it must not
        exist), and write down each rustc that cargo starts. The cargo arguments and RUSTFLAGS are
        to be the ones of build_kernel_aarch64 or build_kernel_x86_64 in unaos/arroyo.
    kernel-rustc-list.py run <list> <work-dir> [<the kernel from make>]
        Run the list without cargo, as the UnaOS side has to, and compare the two kernels.

The list. One line is one rustc, in an order in which each finds what it needs. Tabs part the
fields; in a field, \\n, \\t and \\\\ stand for a newline, a tab and a backslash:

    <kind>  <folder to run it in>  NAME=value ...  --  <argument> ...

<kind> is `target` for code of the kernel, or `host` for a procedural macro that such code uses, or
for what that macro is made of: it has to run where rustc runs. A line

    file  <path>  <contents>

is a file to write first: a build script made it, and one of the crates reads it. Lines that begin
with # are for the reader. These stand for folders, which are elsewhere on each machine:

    {REPO}      this repository        {RUST_SRC}  lib/rustlib/src/rust of the toolchain
    {TARGET}    an empty folder        {REGISTRY}  the crates from crates.io, unpacked
    {SYSROOT}   the toolchain          {CARGO}     cargo itself, which nothing here starts

It differs from what cargo does in three ways. Build scripts are not in it: what each one told cargo
is in the arguments and the environment of the crates after it, and the files that it wrote for them
are `file` lines. The arguments that make rustc report to cargo in JSON are left out.
"""
import collections
import json
import os
import re
import shlex
import subprocess
import sys

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
RECORD = "UNAOS_RUSTC_LIST_RECORD"
# Of the machine or of the one cargo run, not of the crate. CARGO_MAKEFLAGS has handles of cargo's.
NOT_THE_CRATES = ("CARGO_MAKEFLAGS", "LD_LIBRARY_PATH", "PWD", "SHLVL", "SSL_CERT_DIR", "SSL_CERT_FILE", "_")
JSON_ARGUMENTS = ("--error-format=", "--json=", "--diagnostic-width=")


def recorder():
    """What cargo starts instead of rustc: write down the call, then be rustc."""
    with open(os.environ[RECORD], "a") as f:
        json.dump([os.getcwd(), dict(os.environ), sys.argv[2:]], f)
        f.write("\n")
    os.execvp(sys.argv[1], sys.argv[1:])


def value(args, name):
    """The values of an argument, in both of the forms that cargo writes."""
    for i, a in enumerate(args):
        if a == name:
            yield args[i + 1]
        elif a.startswith(name + "="):
            yield a[len(name) + 1:]


def codegen(args, name):
    return next((v[len(name) + 1:] for v in value(args, "-C") if v.startswith(name + "=")), "")


def product(args):
    """The name without its ending of what this rustc makes."""
    name = next(value(args, "--crate-name"))
    return next(value(args, "--out-dir")) + "/" + name + codegen(args, "extra-filename")


def dep_info(args):
    return open(product(args) + ".d").read().splitlines()


def environment_read(args):
    """What env! and option_env! asked for: the names, and the value or None."""
    for line in dep_info(args):
        if line.startswith("# env-dep:"):
            name, given, v = line[len("# env-dep:"):].partition("=")
            yield name, v if given else None


def escape(s):
    return s.replace("\\", "\\\\").replace("\n", "\\n").replace("\t", "\\t")


def unescape(s):
    return re.sub(r"\\(.)", lambda m: {"n": "\n", "t": "\t"}.get(m[1], m[1]), s)


def make(out, work, target, cargo_args):
    os.makedirs(work)
    work = os.path.abspath(work)
    record = work + "/record"
    target = os.path.abspath(target)
    kernel = REPO + "/unaos/crates/kernel"
    environment = dict(os.environ, CARGO_TARGET_DIR=work + "/target", CARGO_BUILD_JOBS="1")
    environment[RECORD] = record
    # Rustup's cargo and rustc add to the environment. Ask them once which programs they start.
    sysroot = subprocess.check_output(["rustc", "--print", "sysroot"], cwd=kernel, text=True).strip()
    environment.update(RUSTC=sysroot + "/bin/rustc", RUSTC_WRAPPER=os.path.abspath(__file__))
    command = [sysroot + "/bin/cargo", "build", "--release", "--offline", "--message-format=json",
               "--target", target] + cargo_args
    print("in", kernel + ":", shlex.join(command), file=sys.stderr)
    cargo = subprocess.run(command, cwd=kernel, env=environment, stdout=subprocess.PIPE, text=True)
    if cargo.returncode:
        sys.exit(cargo.returncode)
    messages = [json.loads(line) for line in cargo.stdout.splitlines() if line.startswith("{")]
    scripts = [m for m in messages if m["reason"] == "build-script-executed"]
    elf = [m["executable"] for m in messages if m.get("executable")][-1]

    calls, probes = [], 0
    for line in open(record):
        cwd, env, args = json.loads(line)
        if "CARGO_CRATE_NAME" not in env:
            probes += "OUT_DIR" in env  # a build script asks rustc what it can do; else cargo asks
            continue
        args = [a for a in args if not a.startswith(JSON_ARGUMENTS)]
        read = {name for name, _ in environment_read(args)}
        env = {k: v for k, v in env.items()
               if k in read or environment.get(k) != v and k not in NOT_THE_CRATES}
        calls.append((cwd, env, args))
    made_by = {product(args): i for i, (_, _, args) in enumerate(calls)}

    def needs(i):
        for v in value(calls[i][2], "--extern"):
            path = v.rpartition("=")[2]
            folder, _, name = os.path.splitext(path)[0].rpartition("/")
            if folder and name.startswith("lib"):
                yield made_by[folder + "/" + name[3:]]

    kinds = {i: "target" for i in range(len(calls)) if any(value(calls[i][2], "--target"))}
    pending = list(kinds)
    while pending:
        for i in needs(pending.pop()):
            if i not in kinds:
                kinds[i] = "host"
                pending.append(i)
    left_out = [i for i in range(len(calls)) if i not in kinds]
    macros = [i for i in kinds if "proc-macro" in value(calls[i][2], "--crate-type")]

    registry = re.compile(r"[^\s=:]*/registry/src/[^/\s]+")
    places = [(work + "/target", "{TARGET}"), (sysroot + "/lib/rustlib/src/rust", "{RUST_SRC}"),
              (sysroot + "/bin/cargo", "{CARGO}"), (sysroot, "{SYSROOT}"), (REPO, "{REPO}")]

    def portable(s):
        for path, name in places:
            s = s.replace(path, name)
        return escape(registry.sub("{REGISTRY}", s))

    sources, read_by = {}, collections.defaultdict(set)
    for i in kinds:
        cwd, _, args = calls[i]
        for name, given in environment_read(args):
            read_by[name + ("" if given is not None else " (not set)")].add(next(value(args, "--crate-name")))
        for line in dep_info(args):
            if line.endswith(":") and not line.startswith("#"):
                path = os.path.join(cwd, line[:-1].replace("\\ ", " "))
                sources[os.path.realpath(path)] = os.path.getsize(path)
    crates = [(next(value(calls[i][2], "--crate-name")), kinds[i]) for i in sorted(kinds)]

    with open(out, "w") as f:
        def note(text=""):
            f.write(("# " + portable(text)).rstrip() + "\n")
        note("Written by unaos/cargo/kernel-rustc-list.py, which says what this is and is not.")
        note(shlex.join(["cargo"] + command[1:]) + "   RUSTFLAGS=" + repr(os.environ.get("RUSTFLAGS", "")))
        note(subprocess.check_output([sysroot + "/bin/rustc", "--version"], text=True).strip())
        note(f"{len(kinds)} rustc: {len(kinds) - len([1 for _, k in crates if k == 'host'])} target, "
             f"{len([1 for _, k in crates if k == 'host'])} host, {len(macros)} of them procedural macros")
        note(f"left out: {len(left_out)} rustc for build scripts, and {len(scripts)} runs of build scripts, "
             f"which ran rustc {probes} times themselves")
        note(f"source read: {len(sources)} files, {sum(sources.values())} bytes")
        for name in sorted(read_by):
            note(f"environment read: {name} by {' '.join(sorted(read_by[name]))}")
        for s in scripts:
            said = [f"{k}={v}" for k in ("cfgs", "env", "linked_libs", "linked_paths") for v in s[k]]
            note(f"build script of {s['package_id'].rpartition('/')[2]}: {' '.join(map(str, said)) or 'nothing'}")
        note("the kernel: " + elf)
        outs = tuple(os.path.realpath(s["out_dir"]) + "/" for s in scripts)
        for path in sorted(p for p in sources if p.startswith(outs)):
            f.write("\t".join(["file", portable(path), portable(open(path).read())]) + "\n")
        for i in sorted(kinds):
            cwd, env, args = calls[i]
            fields = [kinds[i], cwd] + [f"{k}={env[k]}" for k in sorted(env)] + ["--"] + args
            f.write("\t".join(portable(x) for x in fields) + "\n")
    print(*(line for line in open(out) if line.startswith("#")), sep="", end="", file=sys.stderr)


def run(listed, work, wanted):
    os.makedirs(work)
    sysroot = subprocess.check_output(["rustc", "--print", "sysroot"], cwd=REPO + "/unaos", text=True).strip()
    home = os.environ.get("CARGO_HOME", os.path.expanduser("~/.cargo")) + "/registry/src"
    places = {"{TARGET}": os.path.abspath(work), "{RUST_SRC}": sysroot + "/lib/rustlib/src/rust",
              "{CARGO}": sysroot + "/bin/cargo", "{SYSROOT}": sysroot, "{REPO}": REPO,
              "{REGISTRY}": home + "/" + os.listdir(home)[0]}

    def here(s):
        for name, path in places.items():
            s = s.replace(name, path)
        return s

    elf, n = None, 0
    base = {k: os.environ[k] for k in ("PATH", "HOME") if k in os.environ}
    for line in open(listed):
        if line.startswith("# the kernel: "):
            elf = here(line[len("# the kernel: "):].strip())
        if line.startswith("#"):
            continue
        fields = [here(unescape(x)) for x in line.rstrip("\n").split("\t")]
        if fields[0] == "file":
            os.makedirs(os.path.dirname(fields[1]), exist_ok=True)
            open(fields[1], "w").write(fields[2])
            continue
        split = fields.index("--")
        env = dict(base, **dict(x.split("=", 1) for x in fields[2:split]))
        args = fields[split + 1:]
        os.makedirs(next(value(args, "--out-dir")), exist_ok=True)
        subprocess.run([sysroot + "/bin/rustc"] + args, cwd=fields[1], env=env, check=True)
        n += 1
        last = args
    # cargo's last step is a second name for the program.
    made = product(last)
    print(f"{n} rustc ran; the kernel: {made}")
    if wanted:
        same = open(made, "rb").read() == open(wanted, "rb").read()
        print("the same bytes as cargo's" if same else "NOT the same bytes as cargo's")
        sys.exit(not same)


if __name__ == "__main__":
    if RECORD in os.environ:
        recorder()
    elif len(sys.argv) >= 5 and sys.argv[1] == "make":
        make(sys.argv[2], sys.argv[3], sys.argv[4], sys.argv[5:])
    elif len(sys.argv) in (4, 5) and sys.argv[1] == "run":
        run(sys.argv[2], sys.argv[3], (sys.argv[4:] or [None])[0])
    else:
        sys.exit(__doc__)
