// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFKGATES (LEDGER SR2194): the banner's rules against scripts/banner-cert.sh itself, the .rodata rule on programs rustc builds, and
// all three on a real kernel when UNAOS_KERNEL_ELF names one. No kernel is ever started here.
use super::*;
use std::fs;
use std::process::Command;

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/banner-cert.sh")
}

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("kgates-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

/// The head of an ELF for `machine` (all the banner's rules read of one) and these strings.
fn elf(machine: u16, strings: &[&str]) -> Vec<u8> {
    let mut b = vec![0u8; 64];
    b[..6].copy_from_slice(b"\x7fELF\x02\x01");
    b[18..20].copy_from_slice(&machine.to_le_bytes());
    strings.iter().for_each(|s| {
        b.extend_from_slice(s.as_bytes());
        b.extend_from_slice(b"\0\xff\n");
    });
    b
}

/// Ours and the script's word on `art`, equal to the letter; `None` without bash. Returns the output and the code.
fn both(script: &Path, art: &Path, list: &str) -> Option<(String, i32)> {
    let o = Command::new("bash").arg(script).arg(art).arg(list).env("LC_ALL", "C").output().ok()?;
    let theirs = String::from_utf8(o.stdout).unwrap();
    let t = Tables::read(&fs::read_to_string(script).unwrap()).unwrap();
    let (ours, code) = banner(&art.display().to_string(), &fs::read(art).unwrap(), &art.parent().unwrap().join("EFI/BOOT/BOOTX64.EFI"), list, &t).unwrap();
    for (a, b) in ours.lines().zip(theirs.lines()) {
        assert_eq!(a, b, "{list}");
    }
    assert_eq!((ours.len(), code), (theirs.len(), o.status.code().unwrap()), "{list}: {}", String::from_utf8_lossy(&o.stderr));
    Some((ours, code))
}

const NO_BASH: &str = "no bash to run banner-cert.sh with";

#[test]
fn every_outcome_is_the_scripts() {
    let d = dir("outcome");
    let art = d.join("kernel.elf");
    let (wc, smc, boot) = ("[wc-x] activate bare", ":: SMC-BATT: sweep failed (present=false)", "iGPU trace 1 (pre-EBS) collected.");
    let leak = "irqstorage::submit called off a scheduled task";
    fs::write(&art, elf(62, &[wc, smc, wc])).unwrap();
    let ask = |list: &str| both(&script(), &art, list);
    if ask("").is_none() {
        return crate::test_fetch::skipped(NO_BASH);
    }
    let is = |list: &str, code: i32, what: &str| {
        let (said, c) = ask(list).unwrap();
        assert!(c == code && said.contains(what), "{list}: {c} {said}");
    };
    is("", 0, "ok=0 missing/leak=0");
    is("wc,smc", 0, "feature=wc witness=[wc-x] activate bare hits=2 -> OK");
    is("wc,busreg", 1, "hits=0 -> MISSING\n");
    is("wc,nosuch", 2, "feature=nosuch witness=<UNREGISTERED>");
    is("busreg,nosuch", 1, "noverdict=1");
    is("wedge2", 0, "-> NOWITNESS (no gated string literal");
    is("unaos_ivb", 2, "-> NOARTIFACT (");
    // The four ways a row says nothing: a killer, a killer whose exception fails, another arch, a feature that is off.
    is("witness,tegra", 1, "its literal needs 'NOT tegra', and this build carries 'tegra'");
    is("witness,usbdebug", 1, "the exception does NOT hold here — this build does not carry 'wc'");
    is("quarry,orindesk", 1, "exists only in a aarch64 artifact; this one is x86_64");
    is("logts", 0, "its literal also needs 'witness', which");
    is("autolock_fixture", 0, "also needs 'wc or desktop_firmware'");
    // The exception holds, so the row speaks.
    is("witness,usbdebug,wc", 1, "feature=witness witness=:: U1a: no application processors online — ring-3 demo SKIPPED :: hits=0 -> MISSING");
    fs::create_dir_all(d.join("EFI/BOOT")).unwrap();
    fs::write(d.join("EFI/BOOT/BOOTX64.EFI"), boot).unwrap();
    is("unaos_ivb", 0, "hits=1 -> OK");
    fs::write(&art, elf(62, &[leak])).unwrap();
    is("", 1, "hits=1 -> LEAK");
    is("irqstorage", 1, "feature=irqstorage witness=:: bx-blockreq: no block device hits=0 -> MISSING");
    fs::write(&art, elf(183, &[])).unwrap();
    is("tickless,witness,usbdebug,wc", 1, "the artifact's arch is aarch64, not x86_64");
    fs::write(&art, elf(40, &[])).unwrap();
    is("", 0, "arch=elf-machine-40");
    // A big-endian header, and what is no ELF.
    let mut be = elf(0, &[]);
    (be[5], be[19]) = (2, 62);
    fs::write(&art, be).unwrap();
    is("", 0, "arch=x86_64");
    let t = Tables::read(&fs::read_to_string(script()).unwrap()).unwrap();
    assert!(banner("x", b"flat image, no head", &d, "", &t).unwrap_err().contains("banner-cert.sh"));
    fs::remove_dir_all(&d).unwrap();
}

/// A copy of the script with other rows: what the script itself refuses is refused in its words, and a row that cannot be
/// read, which the script would pass over or misread, is refused by name.
#[test]
fn a_table_that_is_broken_is_no_verdict() {
    let d = dir("table");
    let good = fs::read_to_string(script()).unwrap();
    let t = Tables::read(&good).unwrap();
    assert!(t.rows.len() >= 115 && t.controls.len() == 5, "{} rows, {} controls", t.rows.len(), t.controls.len());
    let row = "ahci|AHCI: selfcheck|-|measured\n";
    assert_eq!(good.matches(row).count(), 1);
    let art = d.join("k");
    fs::write(&art, elf(62, &["AHCI: selfcheck"])).unwrap();
    let copy = d.join("copy.sh");
    let mut bash = true;
    for (new, why) in [
        ("ahci|AHCI: selfcheck|a,,b|measured\n", "empty term (a stray comma)"),
        ("ahci|AHCI: selfcheck|,|measured\n", "empty term (a stray comma)"),
        ("ahci|AHCI: selfcheck||measured\n", "the cond field is EMPTY"),
        ("ahci|AHCI: selfcheck|!|measured\n", "'!' with no feature name"),
        ("ahci|AHCI: selfcheck|!a@b|measured\n", "the only qualifier after '@' is 'except:'"),
        ("ahci|AHCI: selfcheck|!a@except:|measured\n", "with an empty specification"),
        ("ahci|AHCI: selfcheck|!a@except:b++c|measured\n", "empty alternative inside '@except:'"),
        ("ahci|AHCI: selfcheck|!a@except:b+c:d|measured\n", "'c:d' is not a feature or arch name"),
        ("ahci|AHCI: selfcheck|!a:b|measured\n", "'a:b' is not a feature name"),
        ("ahci|AHCI: selfcheck|!@except:x|measured\n", "'!' with no feature name"),
        ("ahci|AHCI: selfcheck|wc@except:x|measured\n", "the only positive '@' term is"),
        ("ahci|AHCI: selfcheck|@arch:arm|measured\n", "the only positive '@' term is"),
        ("ahci|AHCI: selfcheck|a+|measured\n", "empty alternative in an OR-group"),
        ("ahci|AHCI: selfcheck|a+b:c|measured\n", "'b:c' is not a feature name"),
        ("ahci|AHCI: selfcheck|a:b|measured\n", "not a feature name"),
        ("ahci|short st|-|measured\n", "is 8 bytes (< 9)"),
        ("ahci|!@boot short st|-|measured\n", "is 8 bytes (< 9)"),
    ] {
        fs::write(&copy, good.replace(row, new)).unwrap();
        let Some((said, code)) = both(&copy, &art, "ahci") else {
            bash = false;
            break;
        };
        assert!(code == 2 && said.contains(why), "{new}: {said}");
    }
    // A string that must be absent, a divergence that is registered, spaces for commas, and a string that starts with a space.
    let registered = "cat <<'REGISTERED'\n";
    for (from, to, list, code, what) in [
        (row, "ahci|!AHCI: selfcheck|-|measured\n", "ahci", 1, "witness=!AHCI: selfcheck hits=1 -> MISSING"),
        (row, "ahci|!AHCI: selfcheck gone|-|measured\n", "ahci", 0, "hits=0 -> OK"),
        (row, "ahci|AHCI: selfcheck|wc smc|measured\n", "ahci", 0, "also needs 'wc'"),
        (registered, "cat <<'REGISTERED'\nwc|known | since\n", "wc,ahci", 0, "   known | since\n"),
    ] {
        fs::write(&copy, good.replace(from, to)).unwrap();
        if let Some((said, c)) = both(&copy, &art, list) {
            assert!(c == code && said.contains(what), "{to}: {said}");
        }
    }
    // A string that runs into itself is counted as grep counts it.
    fs::write(&copy, good.replace(row, "ahci|ababababab|-|measured\n")).unwrap();
    fs::write(&art, elf(62, &["ab".repeat(12).as_str()])).unwrap();
    if let Some((said, _)) = both(&copy, &art, "ahci") {
        assert!(said.contains("witness=ababababab hits=2 -> OK"), "{said}");
    }
    let no = |s: String| Tables::read(&s).err().expect("read");
    for (new, why) in [
        ("ahci|AHCI: selfcheck|measured\n", "not four fields"),
        ("ahci|AHCI: selfcheck|-|measured|x\n", "not four fields"),
        ("# a comment\n", "not four fields"),
        ("\n", "not four fields"),
        ("|AHCI: selfcheck|-|measured\n", "no feature's name"),
        ("a hci|AHCI: selfcheck|-|measured\n", "no feature's name"),
        ("ahci||-|measured\n", "no string"),
        ("ahci|AHCI: selfcheck|-|perhaps\n", "neither measured nor unmeasured-here"),
        ("wc|AHCI: selfcheck|-|measured\n", "there twice"),
    ] {
        let e = no(good.replace(row, new));
        assert!(e.contains(why) && e.contains(new.trim_end()), "{new}: {e}");
    }
    assert!(no(good.replace("bc_table() {", "bc_rows() {")).contains("no table bc_table"));
    assert!(no(good.replace("\nTABLE\n", "\nTABEL\n")).contains("bc_table has no end"));
    assert!(no(good.clone() + "\nbc_table() {\ncat <<'TABLE'\n").contains("there twice"));
    assert!(no(good.replace("instgui|[wc-x] instgui install-go", "[wc-x] instgui install-go")).contains("a row of bc_controls"));
    let from = good.find("wcg-paygo|").unwrap();
    let to = good.find("genet|").unwrap();
    assert!(no(good[..from].to_string() + &good[to..]).contains(" rows, and it had 115"));
    fs::remove_dir_all(&d).unwrap();
    if !bash {
        crate::test_fetch::skipped(NO_BASH);
    }
}

/// Sets of features drawn from the table, on images that carry some of its strings, against the script.
#[test]
fn features_at_random_are_judged_as_the_script_judges_them() {
    const SEED: u64 = 0x5EED_2194;
    const SETS: usize = 60;
    let d = dir("random");
    let (art, sh) = (d.join("k"), script());
    let t = Tables::read(&fs::read_to_string(&sh).unwrap()).unwrap();
    // Those that conditions ask for come up more often, or most rows would say nothing.
    let asked = ["witness", "wc", "desktop_firmware", "tegra", "baremetal", "facet", "ehcihid", "nvidia-kepler", "usbdebug", "ga10bprobe5a"];
    let mut x = SEED;
    let mut one_in = |n: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x % n == 0
    };
    let line = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("recorded/image-line.features")).unwrap();
    let (mut rows, mut speaking) = (std::collections::BTreeSet::new(), 0);
    for i in 0..SETS + 2 {
        let mut list: Vec<&str> = match i {
            0 => vec![],
            1 => line.trim().split(',').collect(),
            _ => t.rows.iter().map(|r| r[0].as_str()).filter(|f| one_in(4) || asked.contains(f) && one_in(2)).collect(),
        };
        if i % 7 == 3 {
            list.push("no-such");
        }
        let strings: Vec<&str> = t.rows.iter().map(|r| &r[1]).chain(t.controls.iter().map(|c| &c.1)).map(|s| s.trim_start_matches("@boot ")).filter(|_| i == 1 || !one_in(12)).collect();
        fs::write(&art, elf(if i % 2 == 1 { 62 } else { 183 }, &strings)).unwrap();
        let Some((said, _)) = both(&sh, &art, &list.join(",")) else { return crate::test_fetch::skipped(NO_BASH) };
        speaking += said.lines().filter(|l| l.starts_with("feature=") && (l.ends_with("OK") || l.ends_with("MISSING"))).count();
        rows.extend(list.iter().map(|s| s.to_string()));
    }
    println!("seed {SEED:#x}: {SETS} sets and the empty one and the image line's; {} features, {speaking} verdicts on a string", rows.len());
    assert!(rows.len() >= 115 && speaking > 400);
    fs::remove_dir_all(&d).unwrap();
}

/// A program with this assembly beside what rustc writes.
fn program(d: &Path, name: &str, asm: &str, uses: &str, more: &[&str]) -> Vec<u8> {
    let (src, out) = (d.join(format!("{name}.rs")), d.join(name));
    fs::write(&src, format!("core::arch::global_asm!(r#\"{asm}\"#);\nunsafe extern \"C\" {{ static {uses}: u8; }}\nfn main() {{ println!(\"{{:p}}\", &raw const {uses}); }}\n")).unwrap();
    let o = Command::new(std::env::var_os("RUSTC").unwrap_or("rustc".into())).args(["--edition", "2024", "-o"]).arg(&out).args(more).arg(&src).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    fs::read(out).unwrap()
}

#[test]
#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
fn code_left_in_rodata_is_found() {
    let d = dir("rodata");
    let look = |b: &[u8]| code_in_rodata(&Image::read(b).unwrap());
    let leaky = program(&d, "leaky", ".section .rodata\n.global lost_entry\nlost_entry: ret\n.global lost_fn\n.type lost_fn,@function\nlost_fn: ret\n.global ap_param_x\nap_param_x: .byte 1\n.global a_table\n.type a_table,@object\na_table: .byte 1\nown_label: .byte 2\n.weak soft\nsoft: .byte 3\n", "lost_entry", &[]);
    assert_eq!(look(&leaky).unwrap(), ["lost_entry  (NOTYPE, .rodata)", "lost_fn  (FUNC, .rodata)"]);
    let whole = program(&d, "whole", ".pushsection .rodata\n.global ap_trampoline_start\nap_trampoline_start: .byte 1\n.popsection\n.pushsection .text\n.global kept_entry\nkept_entry: ret\n.popsection\n", "ap_trampoline_start", &[]);
    assert_eq!(look(&whole).unwrap(), [""; 0]);
    // Stripped, it cannot answer.
    let bare = program(&d, "bare", "", "environ", &["-Cstrip=symbols"]);
    assert!(look(&bare).unwrap_err().contains("no symbol table"));

    // The whole command: codes, and the file of symbols.
    let ask = |b: &[u8], list: &str| {
        fs::write(d.join("k"), b).unwrap();
        run(&Ask { kernel: d.join("k"), list: list.into(), boot: d.join("none"), syms: d.join("k.syms"), script: script() })
    };
    fs::write(d.join("k.syms"), "old").unwrap();
    assert_eq!(ask(&leaky, ""), Ok(1));
    assert_eq!(ask(&whole, ""), Ok(0));
    assert_eq!(fs::read_to_string(d.join("k.syms")).unwrap(), elf_out::symbols(&whole).unwrap());
    assert_eq!(ask(&whole, "wc"), Ok(1));
    assert_eq!(ask(&whole, "nosuch"), Ok(2));
    assert!(ask(b"no elf", "").is_err() && ask(&bare, "").unwrap_err().contains("no symbol table"));
    fs::remove_file(d.join("k")).unwrap();
    let e = run(&Ask { kernel: d.join("k"), list: "".into(), boot: d.join("none"), syms: d.join("k.syms"), script: script() });
    assert!(e.unwrap_err().contains("the kernel's link made no ELF"));
    // A file of symbols that cannot be made leaves none.
    fs::write(d.join("k.syms"), "old").unwrap();
    assert!(symbol_file(b"no elf", &d.join("k.syms")).contains("stays unresolved") && !d.join("k.syms").exists());
    fs::remove_dir_all(&d).unwrap();
}

/// `UNAOS_KERNEL_ELF` names a built kernel, `UNAOS_KERNEL_FEATURES` the list it was built with (the image line's if not set).
#[test]
fn a_real_kernel_answers_as_it_answered_the_tools() {
    let Some(k) = std::env::var_os("UNAOS_KERNEL_ELF").map(PathBuf::from) else { return crate::test_fetch::skipped("UNAOS_KERNEL_ELF names no built kernel") };
    let b = fs::read(&k).unwrap();
    assert_eq!(code_in_rodata(&Image::read(&b).unwrap()).unwrap(), [""; 0]);
    let line = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("recorded/image-line.features")).unwrap();
    let list = std::env::var("UNAOS_KERNEL_FEATURES").unwrap_or(line.trim().into());
    let Some((said, code)) = both(&script(), &k, &list) else { return crate::test_fetch::skipped(NO_BASH) };
    println!("{}: {code}, {}", k.display(), said.lines().find(|l| l.contains(" ok=")).unwrap());
    assert_eq!(code, 0, "{said}");
    let Some(nm) = elf_out::tests::tools().map(|t| t.join("llvm-nm")) else { return crate::test_fetch::skipped("no llvm-nm in this toolchain (component llvm-tools)") };
    let o = Command::new(nm).args(["-n", "-C", "--defined-only"]).arg(&k).output().unwrap();
    let ours = elf_out::symbols(&b).unwrap();
    println!("{} symbols, equal to llvm-nm's", ours.lines().count());
    assert!(o.status.success() && ours.as_bytes() == o.stdout);
}
