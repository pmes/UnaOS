#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
"""elf-sections.py <64-bit little-endian ELF file>: a line for each section with its name, address, size and SHA-256, and what
.comment says. Two programs compared: diff the two outputs. A section marked `memory` is loaded, the others are not."""
import hashlib
import struct
import sys

b = open(sys.argv[1], "rb").read()
assert b[:6] == b"\x7fELF\x02\x01", "not a 64-bit little-endian ELF file"
at, = struct.unpack_from("<Q", b, 40)
size, count, names = struct.unpack_from("<3H", b, 58)
heads = [struct.unpack_from("<IIQQQQ", b, at + i * size) for i in range(count)]
for name, kind, flags, addr, off, length in heads[1:]:
    start = heads[names][4] + name
    name = b[start:b.index(b"\0", start)].decode()
    data = b"" if kind == 8 else b[off:off + length]  # 8: no bytes in the file
    place = "memory" if flags & 2 else "-"
    print(name, place, hex(addr), length, hashlib.sha256(data).hexdigest())
    if name == ".comment":
        for text in data.strip(b"\0").split(b"\0"):
            print("   ", text.decode())
