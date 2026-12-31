#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# Is every name of the libc crate for UnaOS as in the C library's headers, and is it in the C library?
#
#   unaos/libc-crate/check.py <crate> <sysroot> <x86_64|aarch64> <work-dir>
#
#   <crate>      made by lay.sh
#   <sysroot>    made by unaos/llvm-libc/build.sh for that processor
#   <work-dir>   kept between runs
#
# RUSTC names a rustc with rust-src (its cargo is taken from beside it), CC the clang. Fetches nothing and runs no
# program for UnaOS: each side is compiled to a table of numbers, and the tables are read from the object files.
#
#   constants    the value
#   types        size, alignment, signedness of the numbers
#   fields       offset and size, and in C that the type is the same
#   functions    in C that the type is the same, and which never return; in the archives that they are there
#
# Fields that are private in Rust are covered by the size of the whole and by the initialisers. The lists at the end say
# what the headers have and the crate does not.
import os
import re
import struct
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
HEADERS = """arpa/inet.h ctype.h dirent.h dlfcn.h elf.h err.h errno.h fcntl.h inttypes.h libgen.h limits.h link.h locale.h
netdb.h netinet/in.h netinet/tcp.h nl_types.h poll.h pthread.h pwd.h sched.h signal.h spawn.h stddef.h stdint.h stdio.h
stdlib.h string.h strings.h sys/auxv.h sys/file.h sys/ioctl.h sys/mman.h sys/random.h sys/resource.h sys/select.h
sys/socket.h sys/stat.h sys/statvfs.h sys/time.h sys/types.h sys/uio.h sys/utsname.h sys/wait.h time.h unaos/time.h
unistd.h wchar.h wctype.h""".split()

# Where the crate differs from the header on purpose, as it does on every Unix: the C type to compare with.
ON_PURPOSE = {
    "execv": "int (const char *, char *const *)",
    "execve": "int (const char *, char *const *, char *const *)",
}
# One place with two names. Rust has the second, with the type of a signal's handler.
FIELD = {("sigaction", "sa_sigaction"): "sa_handler"}
# Variables in the C library. The crate has them as constants, as on every Unix: compared with the header's initialisers.
VARIABLES = {"in6addr_any": "IN6ADDR_ANY_INIT", "in6addr_loopback": "IN6ADDR_LOOPBACK_INIT"}
PRIMITIVES = {
    "c_char": "char", "c_schar": "signed char", "c_uchar": "unsigned char", "c_short": "short",
    "c_ushort": "unsigned short", "c_int": "int", "c_uint": "unsigned int", "c_long": "long",
    "c_ulong": "unsigned long", "c_longlong": "long long", "c_ulonglong": "unsigned long long", "c_float": "float",
    "c_double": "double", "c_void": "void", "bool": "_Bool", "u8": "uint8_t", "u16": "uint16_t", "u32": "uint32_t",
    "u64": "uint64_t", "i8": "int8_t", "i16": "int16_t", "i32": "int32_t", "i64": "int64_t",
}


def split(text):
    """The parts between the commas that are inside no bracket."""
    parts, depth, part = [], 0, ""
    for i, c in enumerate(text):
        depth += c in "([{" or c == "<"
        depth -= c in ")]}" or (c == ">" and text[i - 1] != "-")
        if c == "," and depth == 0:
            parts.append(part)
            part = ""
        else:
            part += c
    return [p.strip() for p in parts + [part] if p.strip()]


class Crate:
    def __init__(self, folder):
        self.consts, self.types, self.structs, self.fns, self.statics, self.methods = {}, {}, {}, {}, {}, {}
        self.initialisers = {}
        for path, _, names in sorted(os.walk(folder)):
            for name in sorted(names):
                self.read(os.path.join(path, name))

    def read(self, path):
        text = re.sub(r"//.*", "", open(path).read())
        for m in re.finditer(r"\bpub const (\w+): ([^=;]+) = ", text):
            (self.initialisers if m[1].endswith(("_INITIALIZER", "_INIT")) or m[1] in VARIABLES else self.consts)[m[1]] = m[2]
        for m in re.finditer(r"\bpub type (\w+)\s*=\s*([^;]+);", text):
            self.types[m[1]] = re.sub(r"\s+", " ", m[2])
        for m in re.finditer(r"^    pub (?:struct|union) (\w+) \{(.*?)\n    \}", text, re.S | re.M):
            fields = [re.fullmatch(r"(pub )?(\w+): (.+)", f, re.S) for f in split(re.sub(r"\s+", " ", m[2]))]
            self.structs[m[1]] = [(f[2], f[3]) for f in fields if f[1]]
        for m in re.finditer(r"\bpub static (?:mut )?(\w+): ([^;]+);", text):
            self.statics[m[1]] = m[2]
        for m in re.finditer(r"\bpub fn (\w+)\(([^;{]*)\)(?:\s*->\s*([^;{]+))?;", text, re.S):
            self.fns[m[1]] = (split(re.sub(r"\s+", " ", m[2])), (m[3] or "()").strip())
        for m in re.finditer(r"pub unsafe fn (si_\w+)\(&self\) -> [^{]+\{\s*self\.field\((\d+)\)", text):
            self.methods[m[1]] = int(m[2])


class C:
    """Rust's types in C's words."""

    def __init__(self, crate, tags):
        self.crate, self.tags, self.typedefs = crate, tags, []

    def fn(self, params, ret):
        args = [p if p == "..." else self.ty(re.sub(r"^\w+: ", "", p)) for p in params]
        return f"{'void' if ret in ('()', '!') else self.ty(ret)} ({', '.join(args) or 'void'})"

    def ty(self, t):
        t = t.strip()
        for prefix, word in (("*const ", " const *"), ("*mut ", " *")):
            if t.startswith(prefix):
                return self.ty(t[len(prefix):]) + word
        if m := re.fullmatch(r"\[(.+); (\d+)\]", t):
            return self.name(f"{self.ty(m[1])} @[{m[2]}]")
        if m := re.fullmatch(r"Option<(.+?),? ?>", t):
            return self.ty(m[1])
        if m := re.fullmatch(r"(?:unsafe )?extern \"C\" fn\s*\((.*?),? ?\)(?: -> (.+))?", t):
            ret, args = self.fn(split(m[1]), m[2] or "()").split(" (", 1)
            return self.name(f"{ret} (*@)({args}")
        if t in PRIMITIVES:
            return PRIMITIVES[t]
        if t in ("usize", "isize"):
            return {"usize": "size_t", "isize": "ssize_t"}[t]
        if t == "sighandler_t":
            return self.name("void (*@)(int)")
        if t not in self.tags:
            return t
        return f"{self.tags[t]} {t}"

    def name(self, declarator):
        self.typedefs.append(declarator)
        return f"rs_{len(self.typedefs) - 1}"

    def names(self):
        return "".join(f"typedef {d.replace('@', f'rs_{i}')};\n" for i, d in enumerate(self.typedefs))


def table(path):
    """The section `.table` of an ELF file, as 64-bit numbers."""
    data = open(path, "rb").read()
    shoff, = struct.unpack_from("<Q", data, 0x28)
    size, count, strings = struct.unpack_from("<HHH", data, 0x3A)
    heads = [struct.unpack_from("<IIQQQQ", data, shoff + i * size) for i in range(count)]
    for name, _, _, _, offset, length in heads:
        at = heads[strings][4] + name
        if data[at:data.index(b"\0", at)] == b".table":
            return [n for n, in struct.iter_unpack("<Q", data[offset:offset + length])]
    sys.exit(f"check.py: no table in {path}")


def run(command, **options):
    done = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, **options)
    if done.returncode:
        errors = re.findall(r"^error.*(?:\n .*)*|^.*: error: .*", done.stdout, re.M) or done.stdout.splitlines()
        print("\n".join(errors[:40]))
        sys.exit(f"check.py: {os.path.basename(command[0])} failed")
    return done.stdout


def main():
    if len(sys.argv) != 5 or sys.argv[3] not in ("x86_64", "aarch64"):
        sys.exit("usage: check.py <crate> <sysroot> <x86_64|aarch64> <work-dir>")
    laid, sysroot, arch, work = sys.argv[1], sys.argv[2], sys.argv[3], os.path.abspath(sys.argv[4])
    triple = f"{arch}-unknown-unaos"
    include, lib = f"{sysroot}/include/{triple}", f"{sysroot}/lib/{triple}"
    crate = Crate(f"{laid}/src/new/unaos")
    clang = [os.environ.get("CC", "clang"), f"--target={triple}", "-D__unaos__", "-std=c11", "-nostdlibinc", "-isystem", include]
    os.makedirs(f"{work}/src", exist_ok=True)

    includes = "".join(f"#include <{h}>\n" for h in HEADERS)
    open(f"{work}/headers.c", "w").write(includes)
    headers = run(clang + ["-E", "-P", f"{work}/headers.c"])
    macros = run(clang + ["-E", "-dM", f"{work}/headers.c"])
    tags = {m[2]: m[1] for m in re.finditer(r"\b(struct|union)\s+(?:__attribute__\(\([^)]*\)\)\s*)?(\w+)\s*\{", headers)}
    c = C(crate, tags)

    rows, asserts = [], []  # a row: what it is, in C, in Rust
    for n, t in crate.consts.items():
        ours = f"bits({n})" if crate.types.get(t, t).startswith("*") else f"{n} as i128 as u64"
        rows.append((f"value of {n}", f"({c.ty(t)})({n})", ours))
    aliases = {n: t for n, t in crate.types.items() if n != "sighandler_t" and "fn(" not in t}
    numbers = {n for n, t in aliases.items() if not t.startswith("*")}
    primitives = [p for p in PRIMITIVES if p.startswith("c_") and p != "c_void"]
    for n in [*aliases, *crate.structs, *primitives]:
        name = c.ty(n)
        rows.append((f"size of {n}", f"sizeof({name})", f"size_of::<{n}>() as u64"))
        rows.append((f"alignment of {n}", f"_Alignof({name})", f"align_of::<{n}>() as u64"))
        if n in numbers or n in primitives and n not in ("c_float", "c_double"):
            rows.append((f"signedness of {n}", f"(({name})-1 < ({name})0)", f"(!(0 as {n}) < (0 as {n})) as u64"))
    for n, fields in crate.structs.items():
        for f, t in fields:
            name, cf = c.ty(n), FIELD.get((n, f), f)
            rows.append((f"offset of {n}.{f}", f"offsetof({name}, {cf})", f"core::mem::offset_of!({n}, {f}) as u64"))
            rows.append((f"size of {n}.{f}", f"sizeof((({name} *)0)->{cf})", f"size(|x: &{n}| unsafe {{ &raw const x.{f} }})"))
            asserts.append((f"{n}.{f}", f"__typeof__((({name} *)0)->{cf})", c.ty(t)))
    for n, (params, ret) in crate.fns.items():
        asserts.append((n, f"__typeof__({n})", c.fn(params, ret)))
        if n in ON_PURPOSE:
            header, ours = ON_PURPOSE[n], asserts.pop()[2]
            asserts.append((n, f"__typeof__({n})", header))
            print(f"on purpose: {n} is `{ours}` in the crate")
    for n, t in crate.statics.items():
        asserts.append((n, f"__typeof__({n})", c.ty(t)))
    # The initialisers, eight bytes at a time.
    size_line = "".join(f"_Static_assert(sizeof({c.ty(t)}) <= 48, \"{n}\");\n" for n, t in crate.initialisers.items())

    for n, at in crate.methods.items():
        asserts.append((f"{n} is at {at}", None, f"offsetof(siginfo_t, {n}) == 16 + {at}"))
    with open(f"{work}/check.c", "w") as f:
        body = "".join(
            f"_Static_assert({ours if theirs is None else f'__builtin_types_compatible_p({theirs}, {ours})'}, \"{what}\");\n"
            for what, theirs, ours in asserts)
        f.write(f"{includes}{c.names()}{size_line}{body}")
        f.write('__attribute__((section(".table"), used)) const struct {\n')
        f.write(f"unsigned long long rows[{len(rows)}];\n")
        for n, t in crate.initialisers.items():
            f.write(f"_Alignas(8) union {{ {c.ty(t)} it; char all[48]; }} {n}_;\n")
        f.write("} table = {{\n" + "".join(f"(unsigned long long)({x}),\n" for _, x, _ in rows) + "},\n")
        f.write("".join(f"{{ .it = {VARIABLES.get(n, n)} }},\n" for n in crate.initialisers) + "};\n")
    run(clang + ["-Wall", "-ferror-limit=0", "-c", f"{work}/check.c", "-o", f"{work}/check.o"])

    with open(f"{work}/src/lib.rs", "w") as f:
        f.write("#![no_std]\n#![allow(unused_unsafe, ptr_to_integer_transmute_in_consts, unused_comparisons)]\nuse libc::*;\n")
        f.write("const fn bits<T>(p: *mut T) -> u64 { unsafe { core::mem::transmute(p) } }\n")
        f.write("const fn size<T, F>(_: fn(&T) -> *const F) -> u64 { size_of::<F>() as u64 }\n")
        f.write("#[repr(C, align(8))]\n#[derive(Clone, Copy)]\nunion Bytes<T: Copy> { it: T, all: [u8; 48] }\n")
        f.write("const fn bytes<T: Copy>(it: T) -> Bytes<T> { let mut b = Bytes { all: [0; 48] }; b.it = it; b }\n")
        f.write(f"#[repr(C)]\npub struct Table {{\nrows: [u64; {len(rows)}],\n")
        f.write("".join(f"{n}_: Bytes<{t}>,\n" for n, t in crate.initialisers.items()) + "}\n")
        f.write("// SAFETY: nothing but numbers.\nunsafe impl Sync for Table {}\n")
        f.write('#[unsafe(no_mangle)]\n#[unsafe(link_section = ".table")]\n')
        f.write("pub static TABLE: Table = Table {\nrows: [\n" + "".join(f"{r},\n" for _, _, r in rows) + "],\n")
        f.write("".join(f"{n}_: bytes({n}),\n" for n in crate.initialisers) + "};\n")
    with open(f"{work}/Cargo.toml", "w") as f:
        f.write('[package]\nname = "table"\nversion = "0.0.0"\nedition = "2024"\n\n[workspace]\n\n'
                f'[dependencies]\nlibc = {{ path = "{os.path.abspath(laid)}", default-features = false, features = ["extra_traits"] }}\n')
    rustc = os.environ.get("RUSTC", "rustc")
    cargo = os.path.join(os.path.dirname(rustc), "cargo") if "/" in rustc else "cargo"
    print(run([cargo, "rustc", "--offline", "-Zbuild-std=core", "-Zjson-target-spec", "--target", f"{HERE}/../{triple}.json",
               "--", f"--emit=obj={work}/table.o", "-Ccodegen-units=1"], cwd=work, env=os.environ | {"RUSTC": rustc}).count("warning:"),
          "warnings from rustc")

    theirs, ours = table(f"{work}/check.o"), table(f"{work}/table.o")
    bad = 0
    for (what, _, _), a, b in zip(rows, theirs, ours):
        if a != b:
            bad += 1
            print(f"DIFFERENT: {what}: {a:#x} in C, {b:#x} in Rust")
    if theirs[len(rows):] != ours[len(rows):]:
        bad += 1
        print("DIFFERENT: an initialiser", theirs[len(rows):], ours[len(rows):])

    never = set(re.findall(r"\b_Noreturn\s+[\w ]+?[ *]*\b(\w+)\s*\(", headers))
    for n in sorted(never.symmetric_difference(n for n, (_, r) in crate.fns.items() if r == "!")):
        if n in crate.fns:
            bad += 1
            print(f"DIFFERENT: {n}: only one of the two says that it never returns")
    symbols = set()
    for archive in ("libc.a", "libm.a"):
        symbols |= set(re.findall(r"^\S+ [TWDBRV] (\w+)$", run(["llvm-nm", "--defined-only", f"{lib}/{archive}"]), re.M))
    for n in [*crate.fns, *crate.statics, *VARIABLES]:
        if n not in symbols:
            bad += 1
            print(f"ABSENT: {n} is not in the C library")

    known = {*crate.fns, *crate.consts, *crate.initialisers, *crate.types, *crate.structs}
    print("left out, functions:", *sorted({m for m in re.findall(r"^[\w *]+?\b(\w+)\([^;{}]*\)\s*;", headers, re.M)} - known))
    plain = re.findall(r"^#define ([A-Z]\w+) .", macros, re.M)
    print("left out, constants:", *sorted({m for m in plain if not m.startswith(("INT", "UINT", "PRI", "SCN", "DT_", "SH", "STT", "STB", "E", "NT_", "NN_", "R_"))} - known))
    print(f"{arch}: {len(crate.consts)} constants, {len(crate.initialisers)} initialisers, {len(aliases)} names of types, "
          f"{len(crate.structs)} structs with {sum(map(len, crate.structs.values()))} public fields, {len(crate.fns)} functions, "
          f"{len(crate.statics)} variables: {len(rows)} numbers and {len(asserts)} types compared, {bad} wrong")
    sys.exit(1 if bad else 0)


main()
