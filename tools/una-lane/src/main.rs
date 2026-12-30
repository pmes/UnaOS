// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use una_lane::{read, report, stamps, sup};

const USAGE: &str = "una-lane: UnaOS-shaped Linux

  una-lane table [--linuxabi DIR] [--hand FILE]
      read UnaOS's Linux ABI layer and print what it answers. FILE goes with the copy in DIR: hand.tsv with this
      tree's, hand-bench.tsv with the bench's (branch exec-selfhost)
  una-lane run [--linuxabi DIR] [--hand FILE] --home DIR [options] -- PROGRAM ARGS...
      run a Linux program with those answers (root; Linux 5.19 or later)

  --home DIR       the only folder the program may write in
  --waive LIST     names from a report, by commas: Linux answers those (a trailing * takes all that begin so;
                   threads:64 raises a limit). May be given again
  --set rung7      the bench's next rung: ioctl.FIONBIO utimensat linkat statfs fstatfs tgkill stat.fdtime threads:64
  --set stamps-ns  the file times the bench's next kernel gives on UnaFS (unafs-records.md R7a, R12a at d3440535e); utimensat served
  --no-room GLOBS  with stamps-ns: files (whole paths, * = anything, by commas) with no room for nanoseconds
  --no-room-every N  the same for every N-th new file
  --clock-shift S  with stamps-ns: the volume's clock is S seconds off the host's (-10 = set back); --clock-unsure: nobody set it
  --set stamps-fat the same kernel on a FAT volume: times to 2 s, so an edit within two seconds of a build is not built
  --off            shape nothing, only measure and count
  --report FILE    write the report there too
  --log FILE       every differing answer (the first 400 of a name), every program started, every exit

exit: the program's own code; 2 usage; 3 the layer holds something the lane does not understand; 4 the lane cannot run here";

const RUNG7: &[&str] = &["ioctl.FIONBIO", "utimensat", "linkat", "statfs", "fstatfs", "tgkill", "stat.fdtime", "threads:64"];

fn stop(code: i32, m: String) -> ! {
    eprintln!("{m}");
    std::process::exit(code)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let verb = args.next().unwrap_or_default();
    let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut dir = root.join("unaos/crates/kernel/src/arch/x86_64/linuxabi");
    let mut hand = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/hand.tsv"));
    let (mut home, mut rep, mut log, mut off) = (None, None, None, false);
    let (mut stamps, mut room) = (None, stamps::Room::default());
    let (mut shift, mut sure) = (0i64, true);
    let mut waive: Vec<String> = Vec::new();
    let mut argv: Vec<String> = Vec::new();
    while let Some(a) = args.next() {
        let mut val = || args.next().unwrap_or_else(|| stop(2, format!("{a} wants a value\n\n{USAGE}")));
        match a.as_str() {
            "--linuxabi" => dir = val().into(),
            "--hand" => hand = val().into(),
            "--home" => home = Some(val()),
            "--waive" => waive.extend(val().split(',').map(String::from)),
            "--set" => match val().as_str() {
                "rung7" => waive.extend(RUNG7.iter().map(|s| s.to_string())),
                "stamps-ns" => stamps = Some(stamps::Set::Ns),
                "stamps-fat" => stamps = Some(stamps::Set::Fat),
                x => stop(2, format!("no set named {x}")),
            },
            "--no-room" => room.paths.extend(val().split(',').map(String::from)),
            "--no-room-every" => room.every = val().parse().unwrap_or_else(|_| stop(2, "--no-room-every wants a number".into())),
            "--clock-shift" => shift = val().parse::<i64>().unwrap_or_else(|_| stop(2, "--clock-shift wants seconds".into())) * 1_000_000_000,
            "--clock-unsure" => sure = false,
            "--off" => off = true,
            "--report" => rep = Some(val()),
            "--log" => log = Some(val()),
            "--" => {
                argv = args.by_ref().collect();
                break;
            }
            x => stop(2, format!("unknown option {x}\n\n{USAGE}")),
        }
    }
    if !matches!(verb.as_str(), "table" | "run") {
        stop(2, USAGE.into());
    }
    let dir = std::fs::canonicalize(&dir).unwrap_or_else(|e| stop(2, format!("{}: {e}", dir.display())));
    let text = std::fs::read_to_string(&hand).unwrap_or_else(|e| stop(2, format!("{}: {e}", hand.display())));
    let t = read::table(&dir, &text).unwrap_or_else(|p| {
        stop(3, format!("una-lane: {} holds {} things the lane does not understand (cure: hand.tsv, or the reader):\n  {}", dir.display(), p.len(), p.join("\n  ")))
    });
    if verb == "table" {
        print!("{}", report::table_text(&t));
        return;
    }
    let Some(home) = home.and_then(|h| std::fs::canonicalize(h).ok()) else { stop(2, "run wants --home DIR, a folder that is there".into()) };
    if argv.is_empty() {
        stop(2, "run wants -- PROGRAM".into());
    }
    let (mut names, mut raised) = (BTreeSet::new(), BTreeMap::new());
    for w in waive {
        match w.split_once(':').map(|(n, v)| (n.to_string(), v.parse::<u64>())) {
            Some((n, Ok(v))) => {
                raised.insert(n, v);
            }
            Some((_, Err(_))) => stop(2, format!("--waive {w}: not a number")),
            None => {
                names.insert(w);
            }
        }
    }
    println!("una-lane: {} lines of the answers are written by hand ({}), the rest read from {}", t.hand.len(), hand.file_name().unwrap_or_default().display(), dir.display());
    println!("una-lane: waived {names:?} raised {raised:?}{}{}", stamps.map_or(String::new(), |s| format!("; file times {s:?}")), if off { "; SHAPING OFF" } else { "" });
    let cfg = sup::Config {
        home: format!("{}/", home.display()),
        waive: names,
        raised,
        off,
        stamps,
        room,
        shift,
        sure,
        log: log.map(|l| std::fs::File::create(&l).unwrap_or_else(|e| stop(2, format!("{l}: {e}")))),
    };
    match sup::run(&t, cfg, &argv) {
        Ok(s) => {
            let r = report::render(&t, &s, off);
            if let Some(f) = rep {
                if let Err(e) = std::fs::write(&f, &r) {
                    eprintln!("{f}: {e}");
                }
            }
            print!("{r}");
            std::process::exit(s.code)
        }
        Err(e) => stop(4, format!("una-lane: cannot run here: {e}")),
    }
}
