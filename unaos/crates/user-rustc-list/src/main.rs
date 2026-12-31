// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Runs a list of rustc command lines, one after the other, and stops at the first that fails.
//!
//!   rustc-list <rustc> <list> <source root> <output root> [<how many>]
//!
//! This is not a build system. It exists for the first compile of the kernel on UnaOS, before cargo runs there. It
//! does what the list says, all of it, every time: it knows nothing of what is up to date, of features or of crates.
//!
//! The list comes from `unaos/cargo/rustc-list.py`, on a machine that has cargo. One line is one record, and
//! tabs part its fields. In a field `\n`, `\t` and `\\` stand for a newline, a tab and a backslash, and `{SRC}` and
//! `{OUT}` for the two roots. The records:
//!
//!   # ...                                             for the reader
//!   file    <path>  <contents>                        write this file
//!   target  <needs>  <folder>  NAME=value ... -- <argument> ...
//!   host    <needs>  <folder>  NAME=value ... -- <argument> ...
//!                                                     start rustc in that folder. `host` makes a procedural macro,
//!                                                     which runs where rustc runs; here the two are the same
//!   made    <path>                                    a result: its size and SHA-256 are printed
//!
//! `<needs>` are the numbers of the rustc runs whose results this one reads, `1,4`, or `-`. They count from 1 in the
//! order of the list, which is a right order as it stands, so they are not used. Running several at once would need
//! them, and a limit on the threads that each rustc starts.
//!
//! rustc gets the environment of the list, and of this program's own only what `PASSED_ON` names.

use std::error::Error;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, absolute};
use std::process::{Command, ExitCode};
use std::time::Instant;

/// `PATH` is for the linker of a procedural macro on Linux, `TMPDIR` for where rustc may write.
const PASSED_ON: [&str; 2] = ["PATH", "TMPDIR"];

struct Roots {
    source: String,
    output: String,
}

impl Roots {
    /// A field of the list as it is meant on this machine.
    fn field(&self, field: &str) -> Result<String, String> {
        let mut text = String::with_capacity(field.len());
        let mut rest = field;
        while let Some(at) = rest.find(['\\', '{']) {
            text.push_str(&rest[..at]);
            rest = &rest[at..];
            let (len, meant) = if rest.starts_with("{SRC}") {
                (5, self.source.as_str())
            } else if rest.starts_with("{OUT}") {
                (5, self.output.as_str())
            } else if rest.starts_with('{') {
                (1, "{")
            } else if rest.starts_with("\\n") {
                (2, "\n")
            } else if rest.starts_with("\\t") {
                (2, "\t")
            } else if rest.starts_with("\\\\") {
                (2, "\\")
            } else {
                return Err(format!("a backslash with nothing it can stand for: {field}"));
            };
            text.push_str(meant);
            rest = &rest[len..];
        }
        text.push_str(rest);
        Ok(text)
    }
}

/// The record's rustc, ready to start.
fn rustc(program: &Path, fields: &[String]) -> Result<Command, String> {
    let [_needs, folder, rest @ ..] = fields else { return Err("too few fields".into()) };
    let split = rest.iter().position(|f| f == "--").ok_or("no -- before the arguments")?;
    let mut command = Command::new(program);
    command.args(&rest[split + 1..]).current_dir(folder).env_clear();
    for name in PASSED_ON {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    for field in &rest[..split] {
        let (name, value) = field.split_once('=').ok_or_else(|| format!("not NAME=value: {field}"))?;
        command.env(name, value);
    }
    Ok(command)
}

/// The value of an argument that is a field of its own.
fn value_of<'a>(argument: &str, fields: &'a [String]) -> Option<&'a String> {
    let at = fields.iter().position(|f| f == argument)?;
    fields.get(at + 1)
}

fn made(path: &str) -> std::io::Result<()> {
    let bytes = fs::read(path)?;
    let sum: String = crypto_core::sha2::sha256(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    println!("made {path}\n     {} bytes, SHA-256 {sum}", bytes.len());
    Ok(())
}

fn root(argument: &OsStr) -> Result<String, Box<dyn Error>> {
    fs::create_dir_all(argument)?;
    Ok(absolute(argument)?.into_os_string().into_string().map_err(|_| "a root's path is not UTF-8")?)
}

/// `true` if nothing failed.
fn run(program: &OsStr, list: &OsStr, roots: &Roots, most: usize) -> Result<bool, Box<dyn Error>> {
    let program = absolute(program)?;
    let list = fs::read_to_string(list)?;
    let start = Instant::now();
    let mut runs = 0;
    for (number, line) in list.lines().enumerate().map(|(n, line)| (n + 1, line)) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let wrong = |what: String| format!("line {number} of the list: {what}");
        let fields: Vec<String> =
            line.split('\t').map(|f| roots.field(f)).collect::<Result<_, _>>().map_err(wrong)?;
        match (fields[0].as_str(), &fields[1..]) {
            ("file", [path, contents]) => {
                if let Some(folder) = Path::new(path).parent() {
                    fs::create_dir_all(folder).map_err(|e| wrong(format!("{path}: {e}")))?;
                }
                fs::write(path, contents).map_err(|e| wrong(format!("{path}: {e}")))?;
            }
            ("made", [path]) => made(path).map_err(|e| wrong(format!("{path}: {e}")))?,
            ("target" | "host", rest) => {
                if runs == most {
                    println!("stopped after {runs} rustc, as asked, in {:.1} s", start.elapsed().as_secs_f32());
                    return Ok(true);
                }
                let mut command = rustc(&program, rest).map_err(wrong)?;
                // rustc makes this folder itself, but only after it has written the .d file there.
                if let Some(folder) = value_of("--out-dir", rest) {
                    fs::create_dir_all(folder).map_err(|e| wrong(format!("{folder}: {e}")))?;
                }
                let began = Instant::now();
                let status = command.status().map_err(|e| wrong(format!("{}: {e}", program.display())))?;
                runs += 1;
                let name = value_of("--crate-name", rest).map_or("?", String::as_str);
                println!("{runs} {name} {:.1} s", began.elapsed().as_secs_f32());
                if !status.success() {
                    println!("line {number} of the list, rustc number {runs}: {status}");
                    return Ok(false);
                }
            }
            (kind, _) => return Err(wrong(format!("no such record, or not its fields: {kind}")).into()),
        }
    }
    println!("{runs} rustc in {:.1} s, none failed", start.elapsed().as_secs_f32());
    Ok(true)
}

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let (program, list, source, output, most) = match &arguments[..] {
        [program, list, source, output] => (program, list, source, output, Some(usize::MAX)),
        [program, list, source, output, most] => {
            (program, list, source, output, most.to_str().and_then(|n| n.parse().ok()))
        }
        _ => {
            eprintln!("usage: rustc-list <rustc> <list> <source root> <output root> [<how many>]");
            return ExitCode::from(2);
        }
    };
    let result = most.ok_or_else(|| "<how many> is not a number".into()).and_then(|most| {
        let roots = Roots { source: root(source)?, output: root(output)? };
        run(program, list, &roots, most)
    });
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("rustc-list: {e}");
            ExitCode::FAILURE
        }
    }
}
