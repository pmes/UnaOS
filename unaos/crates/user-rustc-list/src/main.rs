// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Runs a list of rustc command lines and what comes after them, and stops at the first failure.
//!
//!   rustc-list <rustc> <list> <source root> <output root> [NAME=value]... [option]...
//!
//!   NAME=value          a value that the list asks for. unaos/arroyo sets UNAOS_GIT_SHA the same way
//!   -j <n>              run up to n rustcs at once; without it, as many as there are processors
//!   --first <n>         run the first n rustcs and nothing after them
//!   --despite-changes   go on although an input is not the one that the list was made from
//!
//! This is not a build system. It exists for the first compile of the kernel on UnaOS, before cargo runs there. It
//! does what the list says, all of it, every time: it knows nothing of what is up to date, of features or of crates.
//!
//! The list comes from `unaos/cargo/rustc-list.py`, on a machine that has cargo. One line is one record, and
//! tabs part its fields. In a field `\n`, `\t` and `\\` stand for a newline, a tab and a backslash, `{SRC}` and
//! `{OUT}` for the two roots, and `{NAME}` for a value. The records, in the order that they have in a list:
//!
//!   # ...                                             for the reader
//!   input   <SHA-256>  <path>                         cargo took the list from this file. It is to be the same, and
//!                                                     with `-` it is not to be there
//!   value   <NAME>                                    this value has to be given
//!   file    <path>  <contents>                        write this file
//!   every   <argument> ...                            arguments for every rustc, after its own
//!   target  <needs>  <folder>  NAME=value ... -- <argument> ...
//!   host    <needs>  <folder>  NAME=value ... -- <argument> ...
//!                                                     start rustc in that folder. `host` makes a procedural macro,
//!                                                     which runs where rustc runs; here the two are the same
//!   strip   <program>  <path>                         write the program without what it does not need to run
//!   flat    <program>  <path>                         write its memory as it is at the start
//!   text    <program>  <path>                         of that only the section .text
//!   symbols <program>  <path>                         write what is at which address
//!   resources <folder>  <path>  <build>               put the resources of the folder into this stripped program
//!   made    <path>                                    a result: its size and SHA-256 are printed
//!
//! `<needs>` are the numbers of the rustc runs whose results this one reads, `1,4`, or `-`. They count from 1 in the
//! order of the list. A rustc also starts threads of its own, for the parts that it cuts a crate into.
//!
//! rustc gets the environment of the list, and of this program's own only what `run.rs` names. A source file that is
//! new or changed makes no list wrong, because rustc finds it by itself. What does is a change in what cargo reads,
//! and those files are the inputs.

mod list;
mod run;

use std::error::Error;
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::num::NonZero;
use std::path::{Path, absolute};
use std::process::ExitCode;
use std::thread::available_parallelism;
use std::time::Instant;

use list::{Names, Record};

type Failure = Box<dyn Error>;

const USAGE: &str = "usage: rustc-list <rustc> <list> <source root> <output root> [NAME=value]... \
                     [-j <n>] [--first <n>] [--despite-changes]";

fn sha256(bytes: &[u8]) -> String {
    crypto_core::sha2::sha256(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// What is wrong with an input, if something is.
fn changed(record: &Record) -> Result<Option<String>, String> {
    let [sum, path] = record.exactly()?;
    match (fs::read(path), sum == "-") {
        (Ok(bytes), false) if sha256(&bytes) == *sum => Ok(None),
        (Ok(_), false) => Ok(Some(format!("{path} is another one"))),
        (Ok(_), true) => Ok(Some(format!("{path} is new"))),
        (Err(e), true) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => Ok(None),
        (Err(e), _) => Ok(Some(format!("{path}: {e}"))),
    }
}

fn write(path: &str, contents: impl AsRef<[u8]>) -> std::io::Result<()> {
    if let Some(folder) = Path::new(path).parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(path, contents)
}

/// One of the steps after the rustcs.
fn after(record: &Record) -> Result<(), Failure> {
    match record.kind.as_str() {
        "made" => {
            let [path] = record.exactly()?;
            let bytes = fs::read(path)?;
            println!("made {path}\n     {} bytes, SHA-256 {}", bytes.len(), sha256(&bytes));
        }
        "resources" => {
            let [folder, path, build] = record.exactly()?;
            let block = una_res::build_block(Path::new(folder), Some(build))?;
            fs::write(path, una_res::stamp(&fs::read(path)?, &block)?)?;
        }
        kind => {
            let [from, to] = record.exactly()?;
            let program = fs::read(from)?;
            let result = match kind {
                "strip" => dynobj_core::strip(&program)?,
                "flat" => dynobj_core::flat(&program, None)?,
                "text" => dynobj_core::flat(&program, Some(b".text"))?,
                _ => dynobj_core::symbols(&program)?.into_bytes(),
            };
            // A flat image can be empty where a wrong link is the reason, and nothing else would tell.
            if result.is_empty() {
                return Err("nothing comes out of it".into());
            }
            write(to, result)?;
        }
    }
    Ok(())
}

struct Options {
    names: Names,
    jobs: NonZero<usize>,
    first: Option<usize>,
    despite_changes: bool,
}

/// `None` if the arguments are not right.
fn options(mut rest: impl Iterator<Item = OsString>) -> Option<Options> {
    let jobs = available_parallelism().unwrap_or(NonZero::<usize>::MIN);
    let mut options = Options { names: Vec::new(), jobs, first: None, despite_changes: false };
    while let Some(argument) = rest.next() {
        let argument = argument.into_string().ok()?;
        match argument.as_str() {
            "-j" => options.jobs = rest.next()?.to_str()?.parse().ok()?,
            "--first" => options.first = Some(rest.next()?.to_str()?.parse().ok()?),
            "--despite-changes" => options.despite_changes = true,
            _ => {
                let (name, value) = argument.split_once('=').filter(|(name, _)| !name.starts_with('-'))?;
                options.names.push((name.to_owned(), value.to_owned()));
            }
        }
    }
    Some(options)
}

fn run([program, list, source, output]: [OsString; 4], mut options: Options) -> Result<(), Failure> {
    let program = absolute(program)?;
    for (name, root) in [("SRC", source), ("OUT", output)] {
        fs::create_dir_all(&root)?;
        let root = absolute(root)?.into_os_string().into_string().map_err(|_| "a root's path is not UTF-8")?;
        options.names.push((name.to_owned(), root));
    }
    let list = list::read(&fs::read_to_string(list)?, &mut options.names)?;

    let changes: Vec<String> = list.inputs.iter().filter_map(|i| changed(i).transpose()).collect::<Result<_, _>>()?;
    if !changes.is_empty() {
        let text = changes.join("\n    ");
        println!("Cargo made this list from other files, so it may now give other command lines:\n    {text}");
        if !options.despite_changes {
            return Err("the list is out of date. Make it again, or use --despite-changes".into());
        }
    }

    let start = Instant::now();
    for record in &list.files {
        let [path, contents] = record.exactly()?;
        write(path, contents).map_err(|e| record.wrong(format!("{path}: {e}")))?;
    }
    run::all(&program, &list, options.first.unwrap_or(usize::MAX), options.jobs)?;
    let count = options.first.unwrap_or(usize::MAX).min(list.rustcs.len());
    println!("{count} rustc in {:.1} s, up to {} at once, none failed", start.elapsed().as_secs_f32(), options.jobs);
    if options.first.is_none() {
        for record in &list.after {
            after(record).map_err(|e| record.wrong(format!("{}: {e}", record.fields.join(" "))))?;
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let mut arguments = std::env::args_os().skip(1);
    let paths: Vec<OsString> = arguments.by_ref().take(4).collect();
    let (Ok(paths), Some(options)) = (<[OsString; 4]>::try_from(paths), options(arguments)) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match run(paths, options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("rustc-list: {e}");
            ExitCode::FAILURE
        }
    }
}
