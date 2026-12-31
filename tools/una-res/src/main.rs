// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! una-res — APPRES (rmbp-ledger B398, MACPARITY §16 B4 / row 38): a program's RESOURCES.
//!
//! A program crate carries a `res/` directory: `app.res` (`key = value` lines: `name`, `signature`,
//! `version`, `kind`, `doctypes` — a comma list of MIME types — and `droptypes`, the same shape, B477) and `icon.svg`. This tool turns it into the
//! resource block `midden_core::res_build` defines — the four text keys, the SVG source, the icon rendered
//! by svg_core at 32, 64 and 128 px and written as RGBA PNGs by pixel_core, and the doc types — and either
//!
//!   * `una-res stamp <res-dir> <elf>`: appends it to a built (stripped) ELF as the NON-ALLOC `SHT_NOTE`
//!     section `.note.unaos.res` (new data, a new `.shstrtab`, a new section-header table at the end of the
//!     file; `e_shoff`/`e_shnum`/`e_shstrndx` patched). No program header names it, so the loader never maps
//!     it. An ELF already stamped is refused; arroyo stamps the fresh objcopy output; or
//!   * `una-res pack <res-dir> <out>`: writes the bare block (the kernel's own apps compile it in);
//!   * `una-res show <elf|block>`: prints the records.
//!
//! The version gets `+<build>` appended when it has none: `--build <id>`, else `$UNAOS_GIT_SHA` (arroyo
//! exports it), else nothing.
use std::path::Path;

use midden_core as mc;
use una_res::{build_block, stamp};

fn die(msg: &str) -> ! {
    eprintln!("una-res: {msg}");
    std::process::exit(1);
}

fn show(bytes: &[u8]) {
    let block = mc::app_res(bytes).unwrap_or(bytes);
    let Some(recs) = mc::res_records(block) else { die("no resource block") };
    for (k, v) in recs {
        match std::str::from_utf8(v) {
            Ok(s) if !k.starts_with(midden_core::RES_KEY_ICON_PREFIX) => println!("{k} = {}", s.replace('\n', ", ")),
            _ => println!("{k} = <{} bytes>", v.len()),
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut build: Option<String> = std::env::var("UNAOS_GIT_SHA").ok();
    let mut pos: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--build" {
            build = args.get(i + 1).cloned();
            i += 2;
            continue;
        }
        pos.push(&args[i]);
        i += 1;
    }
    match pos.as_slice() {
        ["stamp", dir, elf] => {
            let block = build_block(Path::new(dir), build.as_deref()).unwrap_or_else(|e| die(&e));
            let bytes = std::fs::read(elf).unwrap_or_else(|e| die(&format!("{elf}: {e}")));
            let out = stamp(&bytes, &block).unwrap_or_else(|e| die(&format!("{elf}: {e}")));
            std::fs::write(elf, &out).unwrap_or_else(|e| die(&format!("{elf}: {e}")));
            println!("una-res: stamped {elf} block={} bytes file={} -> {}", block.len(), bytes.len(), out.len());
        }
        ["pack", dir, out] => {
            let block = build_block(Path::new(dir), build.as_deref()).unwrap_or_else(|e| die(&e));
            std::fs::write(out, &block).unwrap_or_else(|e| die(&format!("{out}: {e}")));
            println!("una-res: packed {out} block={} bytes", block.len());
        }
        ["show", f] => show(&std::fs::read(f).unwrap_or_else(|e| die(&format!("{f}: {e}")))),
        _ => die("usage: una-res [--build <id>] stamp <res-dir> <elf> | pack <res-dir> <out> | show <elf|block>"),
    }
}
