// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFKGATES (LEDGER SR2194): `builder kernel-gates <kernel.elf> --features <list>` asks a built x86 kernel what arroyo asked it with
// llvm-nm, awk and a script: no code symbol in .rodata, its symbols in a file for tools/flame, and every feature the
// build named in the image itself (BP-gates-4). It starts no program.
//
// The table of features and their strings stays in scripts/banner-cert.sh, which is still the gate of the flat Pi image and
// of the aarch64 kernels and holds the `--registry` check. The rules for an x86 kernel are here too, held to the script's
// output line for line by a test.

use std::fmt::Write;
use std::path::{Path, PathBuf};

use crate::elf_out;
use elf_core::sections::{Image, Symbol};

type Res<T> = Result<T, String>;

const STB_GLOBAL: u8 = 1;
const STT_NOTYPE: u8 = 0;
const STT_FUNC: u8 = 2;

/// GLOBAL code symbols in `.rodata`: the mark of a `global_asm!` that changed the section and did not change it back. The
/// AP trampoline's own labels are data on purpose. An image without a symbol table cannot answer.
fn code_in_rodata(image: &Image) -> Res<Vec<String>> {
    let table = image.symbols().map_err(|b| b.to_string())?.ok_or("no symbol table, so nothing can say what is in .rodata")?;
    let mut bad = Vec::new();
    for s in table.iter() {
        let s: Symbol = s.map_err(|b| b.to_string())?;
        let kind = match s.kind {
            STT_FUNC => "FUNC",
            STT_NOTYPE => "NOTYPE",
            _ => continue,
        };
        // A section's number: 0 is none, and the marks above the table's end are no sections.
        let Some(sect) = image.section(s.section as usize).filter(|t| t.name == b".rodata" || t.name.starts_with(b".rodata.")) else { continue };
        if s.bind == STB_GLOBAL && !s.name.starts_with(b"ap_trampoline_") && !s.name.starts_with(b"ap_param_") {
            bad.push(format!("{}  ({kind}, {})", String::from_utf8_lossy(s.name), String::from_utf8_lossy(sect.name)));
        }
    }
    bad.sort();
    bad.dedup();
    Ok(bad)
}

/// The tables of scripts/banner-cert.sh, as they stand there.
struct Tables {
    /// feature, string, condition, measured or not
    rows: Vec<[String; 4]>,
    /// feature, why its absence is known
    registered: Vec<(String, String)>,
    /// feature, a string that must not be there when the build does not name it
    controls: Vec<(String, String)>,
}

/// The lines of `name() { cat <<'MARK' … MARK`.
fn heredoc<'a>(script: &'a str, name: &str, mark: &str) -> Res<Vec<&'a str>> {
    let head = format!("\n{name}() {{\ncat <<'{mark}'\n");
    let (_, after) = script.split_once(&head).ok_or(format!("no table {name}"))?;
    if after.contains(&head) {
        return Err(format!("the table {name} is there twice"));
    }
    let end = if after.starts_with(&format!("{mark}\n")) { 0 } else { after.find(&format!("\n{mark}\n")).ok_or(format!("the table {name} has no end"))? };
    Ok(after[..end].lines().collect())
}

impl Tables {
    fn read(script: &str) -> Res<Tables> {
        let pairs = |name, mark| -> Res<Vec<(String, String)>> {
            heredoc(script, name, mark)?.into_iter().map(|l| l.split_once('|').filter(|(f, t)| name_ok(f) && !t.is_empty()).map(|(f, t)| (f.into(), t.into())).ok_or(format!("a row of {name} does not parse: {l:?}"))).collect()
        };
        let mut rows: Vec<[String; 4]> = Vec::new();
        for l in heredoc(script, "bc_table", "TABLE")? {
            let bad = |why: &str| format!("a row of bc_table does not parse ({why}): {l:?}");
            let f: Vec<&str> = l.split('|').collect();
            let f: [&str; 4] = f.try_into().map_err(|_| bad("not four fields"))?;
            if !name_ok(f[0]) {
                return Err(bad("no feature's name"));
            }
            if f[1].is_empty() || !(f[3].starts_with("measured") || f[3] == "unmeasured-here") {
                return Err(bad("no string, or neither measured nor unmeasured-here"));
            }
            if rows.iter().any(|r| r[0] == f[0]) {
                return Err(bad("the feature is there twice"));
            }
            rows.push(f.map(String::from));
        }
        if rows.len() < 100 {
            return Err(format!("bc_table has {} rows, and it had 115 when this was written", rows.len()));
        }
        Ok(Tables { rows, registered: pairs("bc_registered", "REGISTERED")?, controls: pairs("bc_controls", "CONTROLS")? })
    }
}

/// The names a knob can make.
fn name_ok(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}

fn empty_part(list: &str, by: char) -> bool {
    list.split(by).any(str::is_empty)
}

/// The words of a comma list, as the shell splits it.
fn words(list: &str) -> impl Iterator<Item = &str> {
    list.split([',', ' ', '\t', '\n']).filter(|w| !w.is_empty())
}

/// Why a condition is none: `feature`, `a+b` (one of them), `!a` (off), `!a@except:b+c` (off, or all of those hold),
/// `@arch:<x86_64|aarch64>`; a comma is AND, `-` is no condition.
fn not_a_condition(cond: &str) -> Option<String> {
    if cond == "-" {
        return None;
    }
    if cond.is_empty() {
        return Some("the cond field is EMPTY (write '-' for no condition)".into());
    }
    if empty_part(cond, ',') {
        return Some("empty term (a stray comma)".into());
    }
    words(cond).find_map(|c| {
        if let Some(body) = c.strip_prefix('!') {
            let mut name = body;
            if let Some((n, spec)) = body.split_once('@') {
                name = n;
                let Some(spec) = spec.strip_prefix("except:") else { return Some(format!("term '{c}': the only qualifier after '@' is 'except:'")) };
                if spec.is_empty() {
                    return Some(format!("term '{c}': '@except:' with an empty specification"));
                }
                if empty_part(spec, '+') {
                    return Some(format!("term '{c}': empty alternative inside '@except:'"));
                }
                if let Some(t) = spec.split('+').find(|t| !name_ok(t)) {
                    return Some(format!("term '{c}': '{t}' is not a feature or arch name"));
                }
            }
            if name.is_empty() {
                return Some(format!("term '{c}': '!' with no feature name"));
            }
            return (!name_ok(name)).then(|| format!("term '{c}': '{name}' is not a feature name"));
        }
        if c == "@arch:x86_64" || c == "@arch:aarch64" {
            return None;
        }
        if c.contains('@') {
            return Some(format!("term '{c}': the only positive '@' term is '@arch:<x86_64|aarch64>'; '@except:' qualifies a NEGATED term only — write '!<feature>@except:<spec>'"));
        }
        if c.contains('+') {
            if empty_part(c, '+') {
                return Some(format!("term '{c}': empty alternative in an OR-group"));
            }
            return c.split('+').find(|t| !name_ok(t)).map(|t| format!("term '{c}': '{t}' is not a feature name"));
        }
        (!name_ok(c)).then(|| format!("term '{c}': not a feature name"))
    })
}

/// Why a row whose condition is well formed says nothing on this build; `None`: it speaks.
fn silent(cond: &str, on: &dyn Fn(&str) -> bool, arch: &str) -> Option<String> {
    if cond == "-" {
        return None;
    }
    words(cond).find_map(|c| {
        if let Some(body) = c.strip_prefix('!') {
            let (name, spec) = body.split_once("@except:").unwrap_or((body, ""));
            if !on(name) {
                return None;
            }
            if spec.is_empty() {
                return Some(format!("(its literal needs 'NOT {name}', and this build carries '{name}' — that configuration makes the code the literal lives in UNREACHABLE, so its absence proves nothing about the feature)"));
            }
            let why = spec.split('+').find_map(|t| match t {
                "x86_64" | "aarch64" => (arch != t).then(|| format!("the artifact's arch is {arch}, not {t}")),
                _ => (!on(t)).then(|| format!("this build does not carry '{t}'")),
            })?;
            return Some(format!("(its literal needs 'NOT {name}' EXCEPT on '{spec}'; this build carries '{name}' and the exception does NOT hold here — {why} — so that configuration makes the code the literal lives in UNREACHABLE, and its absence proves nothing about the feature)"));
        }
        if let Some(a) = c.strip_prefix("@arch:") {
            return (arch != a).then(|| format!("(its literal exists only in a {a} artifact; this one is {arch} — the module is compiled on that arch alone, so the row cannot fire here and says so)"));
        }
        (!c.split('+').any(on)).then(|| format!("(its literal also needs '{}', which this build does not carry)", c.replace('+', " or ")))
    })
}

/// How often `what` stands in `file`, none overlapping, as `grep -a -o -F` counts.
fn hits(file: &[u8], what: &str) -> usize {
    let w = what.as_bytes();
    let (mut n, mut at) = (0, 0);
    // Its first byte first: the image is 27 MB and is asked some sixty times.
    while let Some(i) = file[at..].iter().position(|b| *b == w[0]) {
        at += i;
        if file[at..].starts_with(w) {
            n += 1;
            at += w.len();
        } else {
            at += 1;
        }
    }
    n
}

/// What the script prints for an ELF, and its exit code: 0 all there, 1 one missing or one that was not named, 2 no verdict.
fn banner(path: &str, elf: &[u8], boot: &Path, list: &str, t: &Tables) -> Res<(String, i32)> {
    let machine = elf.get(..20).filter(|h| h.starts_with(b"\x7fELF")).map(|h| if h[5] == 2 { u16::from_be_bytes([h[18], h[19]]) } else { u16::from_le_bytes([h[18], h[19]]) });
    let arch = match machine {
        None => return Err("a flat image is asked by scripts/banner-cert.sh".into()),
        Some(62) => "x86_64".into(),
        Some(183) => "aarch64".into(),
        Some(m) => format!("elf-machine-{m}"),
    };
    let mut o = format!("⚡ banner-cert: artifact={path}\n⚡ banner-cert: banner={list}\n⚡ banner-cert: arch={arch}  (read from the artifact's OWN ELF header (e_machine at 0x12), never from an argument)\n");
    let (mut fail, mut noverdict, mut ok, mut unver, mut nowit, mut reg, mut nmeas, mut nunmeas) = (0, 0, 0, 0, 0, 0, 0, 0);
    let on = |f: &str| list.split(',').any(|x| x == f);
    macro_rules! say {
        ($($t:tt)*) => {{ let _ = writeln!(o, $($t)*); }};
    }
    for [f, token, cond, state] in t.rows.iter().filter(|r| r[1] != "-") {
        if let Some(why) = not_a_condition(cond) {
            say!("❌ banner-cert: NO VERDICT — the cond for '{f}' is not in the grammar: {why}");
            say!("   cond='{cond}'. The forms are: a bare feature; 'a+b' (OR-group); '!a' (negated);");
            say!("   '!a@except:<arch-or-feature>[+…]' (negated with an exception), '@arch:<x86_64|aarch64>' (arch-scoped). Commas are AND.");
            return Ok((o, 2));
        }
        let bare = token.strip_prefix('!').unwrap_or(token);
        let len = bare.strip_prefix("@boot ").unwrap_or(bare).len();
        if len < 9 {
            say!("❌ banner-cert: registry is broken — token for '{f}' is {len} bytes (< 9); LLVM");
            say!("   immediate-encodes short literals out of .rodata, so this row can never certify.");
            return Ok((o, 2));
        }
        if state.starts_with("measured") { nmeas += 1 } else { nunmeas += 1 }
    }
    let boot_file = std::fs::read(boot).ok();
    for f in words(list) {
        let Some([_, token, cond, _]) = t.rows.iter().find(|r| r[0] == f) else {
            say!("feature={f} witness=<UNREGISTERED> hits=- -> UNREGISTERED");
            say!("   ^ the banner names this feature and scripts/banner-cert.sh has no row for it, so");
            say!("     NOTHING about it was checked in the artifact. Add a row (see the seeding recipe");
            say!("     at the top of that file). This is a NO VERDICT, never a pass.");
            noverdict += 1;
            continue;
        };
        if token == "-" {
            say!("feature={f} witness=<none> hits=- -> NOWITNESS ({cond})");
            nowit += 1;
            continue;
        }
        if let Some(why) = silent(cond, &on, &arch) {
            say!("feature={f} witness={token} hits=- -> UNVERIFIABLE {why}");
            unver += 1;
            continue;
        }
        let (absent, token) = token.strip_prefix('!').map_or((false, token.as_str()), |t| (true, t));
        let (file, token) = match token.strip_prefix("@boot ") {
            None => (elf, token),
            Some(t) => match &boot_file {
                Some(b) => (&b[..], t),
                None => {
                    say!("feature={f} witness={t} hits=- -> NOARTIFACT ({} is not on disk)", boot.display());
                    noverdict += 1;
                    continue;
                }
            },
        };
        let n = hits(file, token);
        let shown = if absent { format!("!{token}") } else { token.to_string() };
        if (n == 0) == absent {
            say!("feature={f} witness={shown} hits={n} -> OK");
            ok += 1;
        } else if let Some((_, why)) = t.registered.iter().find(|r| r.0 == f) {
            say!("feature={f} witness={shown} hits={n} -> MISSING (REGISTERED DIVERGENCE — not a finding, and it must reach zero)");
            say!("   {why}");
            reg += 1;
        } else {
            say!("feature={f} witness={shown} hits={n} -> MISSING");
            fail += 1;
        }
    }
    for (f, token) in t.controls.iter().filter(|c| !on(&c.0)) {
        let n = hits(elf, token);
        say!("control={f} witness={token} hits={n} -> {}", if n == 0 { "OK" } else { "LEAK" });
        fail += (n > 0) as i32;
    }
    say!("⚡ banner-cert: ok={ok} missing/leak={fail} registered-divergences={reg} unverifiable={unver} nowitness={nowit} noverdict={noverdict}  (table: {nmeas} measured, {nunmeas} unmeasured-here)");
    if reg > 0 {
        say!("⚠ banner-cert: {reg} REGISTERED DIVERGENCE(S) above — the banner lies about them TODAY, by a mechanism this gate cannot fix. They are NOT findings and each must reach zero.");
    }
    if fail > 0 {
        say!("❌ banner-cert: the banner and the artifact DISAGREE — this media is red.");
        say!("   A MISSING means the build printed a feature it did not compile in; a LEAK means it");
        say!("   compiled in a feature it never printed. Do not cut a card from it.");
        return Ok((o, 1));
    }
    if noverdict > 0 {
        say!("❌ banner-cert: NO VERDICT for {noverdict} banner feature(s) — the gate did not run on them.");
        return Ok((o, 2));
    }
    match reg {
        0 => say!("✅ banner-cert: every feature the banner named is in the artifact."),
        _ => say!("✅ banner-cert: every feature the banner named is in the artifact, EXCEPT the {reg} registered divergence(s) named above."),
    }
    Ok((o, 0))
}

/// kernel.syms: a build does without it, but not with an older one.
fn symbol_file(elf: &[u8], to: &Path) -> String {
    let _ = std::fs::remove_file(to);
    let made = elf_out::symbols(elf).and_then(|s| std::fs::write(to, &s).map(|()| s.lines().count()).map_err(|e| e.to_string()));
    match made {
        Ok(n) => format!("  • symbols: {} ({n} lines)", to.display()),
        Err(e) => {
            let _ = std::fs::remove_file(to);
            format!("  • symbols: none for this kernel ({e}), so no {} (prof dump stays unresolved)", to.display())
        }
    }
}

struct Ask {
    kernel: PathBuf,
    list: String,
    boot: PathBuf,
    syms: PathBuf,
    script: PathBuf,
}

/// The exit code; an `Err` is a gate that could not be asked, and stops the build as well.
fn run(a: &Ask) -> Res<i32> {
    let elf = std::fs::read(&a.kernel).map_err(|e| format!("{}: {e}: the kernel's link made no ELF", a.kernel.display()))?;
    let image = Image::read(&elf).map_err(|e| format!("{}: {e}", a.kernel.display()))?;
    if image.machine() != 62 {
        return Err(format!("{} is no x86_64 kernel; scripts/banner-cert.sh asks the others", a.kernel.display()));
    }
    let bad = code_in_rodata(&image).map_err(|e| format!(".rodata gate: {e}"))?;
    if !bad.is_empty() {
        println!(".rodata gate: GLOBAL code symbol(s) assembled into .rodata in {}:", a.kernel.display());
        bad.iter().for_each(|b| println!("       {b}"));
        println!("       A global_asm! block changed the section and did not change it back, so the codegen unit");
        println!("       appended the symbol(s) above into .rodata. Wrap the block in .pushsection/.popsection");
        println!("       (see arch/x86_64/smp.rs, the AP trampoline).");
        return Ok(1);
    }
    println!("✅ .rodata gate: no GLOBAL code symbol in .rodata (only the AP trampoline's own labels)");
    println!("{}", symbol_file(&elf, &a.syms));
    let script = std::fs::read_to_string(&a.script).map_err(|e| format!("{}: {e}", a.script.display()))?;
    let tables = Tables::read(&script).map_err(|e| format!("{}: {e}", a.script.display()))?;
    println!("   banner table: {} rows, {} controls, read from {}", tables.rows.len(), tables.controls.len(), a.script.display());
    let (said, code) = banner(&a.kernel.display().to_string(), &elf, &a.boot, &a.list, &tables)?;
    print!("{said}");
    Ok(code)
}

/// `builder kernel-gates <kernel.elf> --features <list> [--boot <file>] [--syms <file>]`: true if this was that command.
pub fn command() -> bool {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.first().map(String::as_str) != Some("kernel-gates") {
        return false;
    }
    let (mut kernel, mut list, mut boot, mut syms, mut good) = (None, None, None, None, true);
    let mut rest = a[1..].iter();
    while let Some(x) = rest.next() {
        let slot = match x.as_str() {
            "--features" => &mut list,
            "--boot" => &mut boot,
            "--syms" => &mut syms,
            x if !x.starts_with('-') && kernel.is_none() => {
                kernel = Some(PathBuf::from(x));
                continue;
            }
            _ => {
                good = false;
                break;
            }
        };
        *slot = rest.next().cloned();
        good &= slot.is_some();
    }
    let (Some(kernel), Some(list), true) = (kernel, list, good) else {
        eprintln!("usage: builder kernel-gates <kernel.elf> --features <list> [--boot <BOOTX64.EFI>] [--syms <file>]");
        std::process::exit(2);
    };
    // The builder runs in unaos/builder.
    let beside = kernel.parent().unwrap_or(Path::new("")).join("EFI/BOOT/BOOTX64.EFI");
    let ask = Ask { boot: boot.map_or(beside, PathBuf::from), syms: syms.map_or("../target/kernel.syms".into(), PathBuf::from), script: "../scripts/banner-cert.sh".into(), kernel, list };
    let code = run(&ask).unwrap_or_else(|e| {
        eprintln!("kernel-gates: {e}");
        1
    });
    if code != 0 {
        std::process::exit(code);
    }
    true
}

#[cfg(test)]
#[path = "kernel_gates_tests.rs"]
mod tests;
