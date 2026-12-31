#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
"""The rustc command lines that cargo runs for one of our programs, as a plain list.

This is NOT a build system. It has one purpose: the first compile of the kernel on UnaOS by rustc
alone, before cargo runs there. On that day this file and the lists go. The kernel is built by
unaos/arroyo, with cargo.

    rustc-list.py make <list> <work-dir> <crate-folder> [--then=<step>]... [cargo argument]...
        Build the crate with cargo, offline and one crate at a time, in <work-dir> (it must not
        exist), and write down each rustc that cargo starts. The cargo arguments and RUSTFLAGS are
        to be the ones that unaos/arroyo uses for the crate. unaos/cargo/lists.sh has them for the
        lists of this folder, and the steps, which are what unaos/arroyo does with cargo's result:
            strip:<binary>:<to>           llvm-objcopy --strip-all
            flat:<binary>:<to>            llvm-objcopy -O binary
            text:<binary>:<to>            llvm-objcopy -O binary --only-section=.text
            symbols:<binary>:<to>         llvm-nm -n -C --defined-only
            resources:<folder>:<file>     una-res stamp <folder> <file>, into a file made before
        <to> is under {OUT}, or in the repository if it starts with unaos/. The steps are done here
        with those tools too, and the list says what came out.
    rustc-list.py gather <source-root> <list>...
        Copy what the lists read into <source-root> (it must not exist), from this machine.

unaos/crates/user-rustc-list runs a list, on UnaOS and on Linux; its main.rs says what the records
are. The paths of a list are under two roots, which are given when it is run:

    {SRC}/UnaOS      this repository          {SRC}/crates    crates from crates.io, unpacked
    {SRC}/rust-src   rust-src of the toolchain, the folder above library/
    {OUT}            what is made

A list differs from what cargo does in this. Build scripts are not in it: what each one told cargo is
in the arguments and the environment of the crates after it, and the files that it wrote for them are
`file` records. The arguments that make rustc report to cargo in JSON are left out, and so is the
variable CARGO, which names cargo itself. --remap-path-prefix is added: the names of source files that
get into a program are the ones they had where the list was made. So the roots do not change the
result, and it is the same as cargo's.

A list holds for every commit in which its inputs are the same: the `input` records, which are the
files that cargo takes the graph from (Cargo.toml, Cargo.lock, .cargo/config.toml, build.rs and what
that reads) with their SHA-256. rustc finds the source files by itself, so a change in them makes no
list stale. A VALUES variable is not in a list, but its name is, and the value is given when the list
is run.
"""
import collections
import hashlib
import json
import os
import re
import shlex
import shutil
import subprocess
import sys

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.realpath(__file__))))
RECORD = "UNAOS_RUSTC_LIST_RECORD"
# Of the machine or of the one cargo run, not of the crate. CARGO_MAKEFLAGS has handles of cargo's.
NOT_THE_CRATES = ("CARGO", "CARGO_MAKEFLAGS", "LD_LIBRARY_PATH", "PWD", "SHLVL", "SSL_CERT_DIR",
                  "SSL_CERT_FILE", "_")
VALUES = ("UNAOS_GIT_SHA",)  # these name the state of the tree, so they are new in every commit
JSON_ARGUMENTS = ("--error-format=", "--json=", "--diagnostic-width=")


def recorder():
    """What cargo starts instead of rustc: write down the call, then be rustc."""
    with open(os.environ[RECORD], "a") as f:
        json.dump([os.getcwd(), dict(os.environ), sys.argv[2:]], f)
        f.write("\n")
    os.execvp(sys.argv[1], sys.argv[1:])


def toolchain(folder):
    """Its folder. Rustup's cargo and rustc add to the environment, so its own are used."""
    return subprocess.check_output(["rustc", "--print", "sysroot"], cwd=folder, text=True).strip()


def registry():
    home = os.environ.get("CARGO_HOME", os.path.expanduser("~/.cargo")) + "/registry/src"
    folder, = (name for name in os.listdir(home) if name.startswith("index.crates.io-"))
    return home + "/" + folder


def value(args, name):
    """The values of an argument, in both of the forms that cargo writes."""
    for i, a in enumerate(args):
        if a == name:
            yield args[i + 1]
        elif a.startswith(name + "="):
            yield a[len(name) + 1:]


def crate(args):
    return next(value(args, "--crate-name"))


def product(args):
    """The name without its ending of what this rustc makes."""
    extra = [v.partition("=")[2] for v in value(args, "-C") if v.startswith("extra-filename=")]
    return next(value(args, "--out-dir")) + "/" + crate(args) + "".join(extra[-1:])


def dep_info(args):
    return open(product(args) + ".d").read().splitlines()


def environment_read(args):
    """What env! and option_env! asked for: the names, and the value or None."""
    for line in dep_info(args):
        if line.startswith("# env-dep:"):
            name, given, v = line[len("# env-dep:"):].partition("=")
            yield name, v if given else None


def inputs(folder, calls, scripts):
    """The files that decide what cargo does, of this repository and of rust-src. Some are not there,
    and would matter if they were."""
    std = toolchain(folder) + "/lib/rustlib/src/rust"
    found = {std + "/library/Cargo.lock"}

    def above(start, top, name):
        while start.startswith(top):
            yield start + "/" + name
            start = os.path.dirname(start)

    found.update(above(folder, REPO, ".cargo/config.toml"))
    found.update(above(folder, REPO, "rust-toolchain.toml"))
    found.update(filter(os.path.exists, above(folder, REPO, "Cargo.lock")))
    for _, env, _ in calls:
        package = os.path.realpath(env["CARGO_MANIFEST_DIR"])
        for top in (REPO, std):
            if package.startswith(top + "/"):
                found.add(package + "/build.rs")
                found.update(filter(os.path.exists, above(package, top, "Cargo.toml")))
    for script in scripts:
        package = re.match(r"path\+file://([^#]*)", script["package_id"])
        if package:
            for line in open(os.path.dirname(script["out_dir"]) + "/run/stdout"):
                said = re.match(r"cargo::?rerun-if-changed=(.*)", line)
                if said:
                    path = os.path.realpath(os.path.join(package[1], said[1]))
                    if os.path.isdir(path):
                        found.update(at + "/" + name for at, _, names in os.walk(path) for name in names)
                    else:
                        found.add(path)
    return sorted(found)


def sha256(path):
    return hashlib.sha256(open(path, "rb").read()).hexdigest()


def after(steps, results, work):
    """Do the steps with the tools that unaos/arroyo uses. The records, and the files in order."""
    host = re.search("host: (.*)", subprocess.check_output(["rustc", "-vV"], cwd=REPO, text=True))[1]
    tools = f"{toolchain(REPO)}/lib/rustlib/{host}/bin/"
    target = work + "/target"
    binaries = {os.path.basename(path): path for path in results}
    stamp = {k: v for k, v in os.environ.items() if k != "RUSTFLAGS"}
    stamp["CARGO_TARGET_DIR"] = work + "-una-res"
    records, files = [], []
    for step in steps:
        kind, given, to = step.split(":")
        to = f"{REPO}/{to}" if to.startswith("unaos/") else f"{target}/{to}"
        os.makedirs(os.path.dirname(to), exist_ok=True)
        if kind == "resources":
            given = f"{REPO}/{given}"
            subprocess.run(["cargo", "run", "--release", "--offline", "-q", "-p", "una-res", "--", "stamp",
                            given, to], cwd=REPO, check=True, stdout=sys.stderr, env=stamp)
        else:
            given = binaries[given]
            if kind == "symbols":
                subprocess.run([tools + "llvm-nm", "-n", "-C", "--defined-only", given], check=True,
                               stdout=open(to, "w"))
            else:
                how = {"strip": ["--strip-all"], "flat": ["-O", "binary"],
                       "text": ["-O", "binary", "--only-section=.text"]}[kind]
                subprocess.run([tools + "llvm-objcopy"] + how + [given, to], check=True)
        records.append((kind, given, to) + (("{UNAOS_GIT_SHA}",) if kind == "resources" else ()))
        if to not in files:
            files.append(to)
    return records, files


def make(out, work, folder, cargo_args):
    os.makedirs(work)
    work = os.path.realpath(work)
    folder = os.path.realpath(folder)
    steps = [a[len("--then="):] for a in cargo_args if a.startswith("--then=")]
    cargo_args = [a for a in cargo_args if not a.startswith("--then=")]
    record = work + "/record"
    environment = dict(os.environ, CARGO_TARGET_DIR=work + "/target", CARGO_BUILD_JOBS="1")
    environment[RECORD] = record
    sysroot = toolchain(folder)
    environment.update(RUSTC=sysroot + "/bin/rustc", RUSTC_WRAPPER=os.path.abspath(__file__))
    command = [sysroot + "/bin/cargo", "build", "--release", "--offline",
               "--message-format=json"] + cargo_args
    print("in", folder + ":", shlex.join(command), file=sys.stderr)
    cargo = subprocess.run(command, cwd=folder, env=environment, stdout=subprocess.PIPE, text=True)
    if cargo.returncode:
        sys.exit(cargo.returncode)
    messages = [json.loads(line) for line in cargo.stdout.splitlines() if line.startswith("{")]
    scripts = [m for m in messages if m["reason"] == "build-script-executed"]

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
            where, _, name = os.path.splitext(v.rpartition("=")[2])[0].rpartition("/")
            if where and name.startswith("lib"):
                yield made_by[where + "/" + name[3:]]

    kinds = {i: "target" for i in range(len(calls)) if any(value(calls[i][2], "--target"))}
    pending = list(kinds)
    while pending:
        for i in needs(pending.pop()):
            if i not in kinds:
                kinds[i] = "host"
                pending.append(i)
    kept = sorted(kinds)
    number = {i: n for n, i in enumerate(kept, 1)}
    hosts = sum(1 for k in kinds.values() if k == "host")
    macros = sum(1 for i in kept if "proc-macro" in value(calls[i][2], "--crate-type"))

    places = [(work + "/target", "{OUT}"), (registry(), "{SRC}/crates"),
              (sysroot + "/lib/rustlib/src/rust", "{SRC}/rust-src"), (REPO, "{SRC}/UnaOS")]

    def portable(s):
        assert "{SRC}" not in s and "{OUT}" not in s, s
        for path, name in places:
            s = s.replace(path, name)
        return s.replace("\\", "\\\\").replace("\n", "\\n").replace("\t", "\\t")

    same_names = [f"--remap-path-prefix={name}={path}" for path, name in places]

    def variable(name, given):
        return f"{name}={{{name}}}" if name in VALUES else portable(f"{name}={given}")

    sources, read_by = {}, collections.defaultdict(set)
    for i in kept:
        cwd, _, args = calls[i]
        for name, given in environment_read(args):
            read_by[name + ("" if given is not None else " (not set)")].add(crate(args))
        for line in dep_info(args):
            if line.endswith(":") and not line.startswith("#"):
                path = os.path.realpath(os.path.join(cwd, line[:-1].replace("\\ ", " ")))
                sources[path] = os.path.getsize(path)

    results = []
    for i in kept:
        if "bin" in value(calls[i][2], "--crate-type"):
            name = product(calls[i][2])
            results.append(name if os.path.exists(name) else name + ".efi")
    after_records, after_files = after(steps, results, work)

    with open(out, "w") as f:
        def note(text):
            f.write("# " + portable(text) + "\n")
        note("Written by unaos/cargo/rustc-list.py, which says what this is and is not.")
        note(f"in {folder}: " + shlex.join(["cargo"] + command[1:]))
        if os.environ.get("RUSTFLAGS"):
            note("RUSTFLAGS=" + os.environ["RUSTFLAGS"])
        state = ["git", "describe", "--always", "--abbrev=10", "--dirty", "--exclude=*"]
        note("made of " + subprocess.check_output(state, cwd=REPO, text=True).strip() + "".join(
            f", with {name}={environment[name]}" for name in VALUES if name in environment))
        note(subprocess.check_output([sysroot + "/bin/rustc", "--version"], text=True).strip())
        note(f"{len(kept)} rustc: {len(kept) - hosts} target, {hosts} host, {macros} of them procedural macros")
        note(f"left out: {len(calls) - len(kept)} rustc for build scripts, and {len(scripts)} runs of "
             f"build scripts, which ran rustc {probes} times themselves")
        note(f"source read: {len(sources)} files, {sum(sources.values())} bytes")
        ours = {path[len(REPO) + 1:].partition("/")[0] for path in sources if path.startswith(REPO + "/")}
        note("of this repository, in " + " ".join(f"{REPO}/{top}/" for top in sorted(ours)))
        for path in sorted(p for p in sources if p.startswith(REPO + "/unaos/target/")):
            note(f"made by another list, to be run before: {path}")
        for name in sorted(read_by):
            note(f"environment read: {name} by {' '.join(sorted(read_by[name]))}")
        for s in scripts:
            said = [f"{k}={v}" for k in ("cfgs", "env", "linked_libs", "linked_paths") for v in s[k]]
            note(f"build script of {s['package_id'].rpartition('/')[2]}: {' '.join(map(str, said)) or 'nothing'}")
        for path in results:
            note(f"cargo made {sha256(path)} {os.path.basename(path)}")
        for path in after_files:
            note(f"then came {sha256(path)} {path[len(work + '/target/'):] if path.startswith(work) else path}")
        outs = tuple(os.path.realpath(s["out_dir"]) + "/" for s in scripts)
        for path in inputs(folder, calls, scripts):
            f.write("\t".join(["input", sha256(path) if os.path.exists(path) else "-", portable(path)]) + "\n")
        for name in VALUES:
            if name in read_by or any("{" + name + "}" in step for step in after_records):
                f.write(f"value\t{name}\n")
        for path in sorted(p for p in sources if p.startswith(outs)):
            f.write("\t".join(["file", portable(path), portable(open(path).read())]) + "\n")
        f.write("\t".join(["every"] + same_names) + "\n")
        for i in kept:
            cwd, env, args = calls[i]
            needed = ",".join(str(number[n]) for n in sorted(set(needs(i)))) or "-"
            variables = [variable(k, env[k]) for k in sorted(env)]
            f.write("\t".join([kinds[i], needed, portable(cwd)] + variables + ["--"]
                              + [portable(a) for a in args]) + "\n")
        for step in after_records:
            f.write("\t".join([portable(field) for field in step[:3]] + list(step[3:])) + "\n")
        for path in results + after_files:
            f.write("made\t" + portable(path) + "\n")
    print(*(line for line in open(out) if line.startswith("#")), sep="", end="", file=sys.stderr)


def gather(root, lists):
    text = "".join(open(name).read() for name in lists)
    os.makedirs(root)
    for name in sorted(set(re.findall(r"\{SRC\}/crates/([^/\t\n]+)", text))):
        shutil.copytree(f"{registry()}/{name}", f"{root}/crates/{name}")
    shutil.copytree(toolchain(REPO + "/unaos") + "/lib/rustlib/src/rust/library", root + "/rust-src/library")
    tops = sorted(set(re.findall(r"\{SRC\}/UnaOS/([^/\t\n]+)[/\t\n]", text)))
    for name in subprocess.check_output(["git", "ls-files", "-z"] + tops, cwd=REPO, text=True).split("\0"):
        if name and os.path.isfile(f"{REPO}/{name}"):
            os.makedirs(os.path.dirname(f"{root}/UnaOS/{name}"), exist_ok=True)
            shutil.copy(f"{REPO}/{name}", f"{root}/UnaOS/{name}")


if __name__ == "__main__":
    if RECORD in os.environ:
        recorder()
    elif len(sys.argv) >= 5 and sys.argv[1] == "make":
        make(sys.argv[2], sys.argv[3], sys.argv[4], sys.argv[5:])
    elif len(sys.argv) >= 4 and sys.argv[1] == "gather":
        gather(sys.argv[2], sys.argv[3:])
    else:
        sys.exit(__doc__)
