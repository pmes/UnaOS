// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Reads a list. What the records are is in `main.rs`.

use std::ops::Range;

/// What `{NAME}` stands for in a field: the two roots, and the values that are given for this run.
pub type Names = Vec<(String, String)>;

/// One line of the list, with its fields as they are meant on this machine.
pub struct Record {
    /// Its number, to tell about it.
    pub line: usize,
    pub kind: String,
    pub fields: Vec<String>,
}

impl Record {
    pub fn wrong(&self, what: impl std::fmt::Display) -> String {
        format!("line {} of the list ({}): {what}", self.line, self.kind)
    }

    /// The fields, if there are `N`.
    pub fn exactly<const N: usize>(&self) -> Result<&[String; N], String> {
        self.fields.as_slice().try_into().map_err(|_| self.wrong(format!("not {N} fields")))
    }
}

/// One start of rustc.
pub struct Rustc {
    pub record: Record,
    /// The places in the list of rustcs of those whose results it reads. They are all before it.
    pub needs: Vec<usize>,
    pub folder: String,
    pub variables: Vec<(String, String)>,
    arguments: Range<usize>,
}

impl Rustc {
    fn new(record: Record, before: usize) -> Result<Rustc, String> {
        let [needs, folder, ..] = record.fields.as_slice() else { return Err(record.wrong("too few fields")) };
        let numbers = needs.split(',').filter(|_| needs != "-");
        let needs = numbers
            .map(|n| n.parse().ok().filter(|n| (1..=before).contains(n)).map(|n| n - 1))
            .collect::<Option<_>>()
            .ok_or_else(|| record.wrong("it needs something that is not before it"))?;
        let rest = &record.fields[2..];
        let split = rest.iter().position(|f| f == "--").ok_or_else(|| record.wrong("no -- before the arguments"))?;
        let variables = rest[..split].iter().map(|f| f.split_once('='));
        let variables = variables
            .map(|v| v.map(|(name, value)| (name.to_owned(), value.to_owned())))
            .collect::<Option<_>>()
            .ok_or_else(|| record.wrong("something before the -- is not NAME=value"))?;
        let arguments = 2 + split + 1..record.fields.len();
        Ok(Rustc { needs, folder: folder.clone(), variables, arguments, record })
    }

    pub fn arguments(&self) -> &[String] {
        &self.record.fields[self.arguments.clone()]
    }

    /// The value of an argument that is a field of its own.
    pub fn value_of(&self, argument: &str) -> Option<&String> {
        let arguments = self.arguments();
        arguments.get(arguments.iter().position(|a| a == argument)? + 1)
    }

    pub fn crate_name(&self) -> &str {
        self.value_of("--crate-name").map_or("?", String::as_str)
    }
}

#[derive(Default)]
pub struct List {
    pub inputs: Vec<Record>,
    pub files: Vec<Record>,
    /// Arguments for every rustc, after its own.
    pub every: Vec<String>,
    pub rustcs: Vec<Rustc>,
    /// What is done with the results, in this order.
    pub after: Vec<Record>,
}

/// The list, and why it cannot be used if something is wrong with it.
pub fn read(text: &str, names: &mut Names) -> Result<List, String> {
    let mut list = List::default();
    // Values that the list wants, so that all that are missing can be told at once.
    let mut missing = Vec::new();
    for (line, text) in text.lines().enumerate().map(|(n, line)| (n + 1, line)) {
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        let mut fields = text.split('\t');
        let kind = fields.next().unwrap_or_default().to_owned();
        if !missing.is_empty() && kind != "value" {
            return Err(format!("the list needs a value: {}", missing.join(", ")));
        }
        let fields = fields.map(|f| field(f, names)).collect::<Result<Vec<_>, _>>();
        let record = Record { line, kind, fields: fields.map_err(|e| format!("line {line} of the list: {e}"))? };
        match record.kind.as_str() {
            "input" => list.inputs.push(record),
            "file" => list.files.push(record),
            "every" => list.every = record.fields,
            "target" | "host" => list.rustcs.push(Rustc::new(record, list.rustcs.len())?),
            "strip" | "flat" | "text" | "symbols" | "resources" | "made" => list.after.push(record),
            "value" => {
                let [name] = record.exactly()?;
                if !names.iter().any(|(n, _)| n == name) {
                    missing.push(format!("{name}=..."));
                }
            }
            _ => return Err(record.wrong("no such record")),
        }
    }
    Ok(list)
}

/// A field as it is meant on this machine.
fn field(field: &str, names: &Names) -> Result<String, String> {
    let mut text = String::with_capacity(field.len());
    let mut rest = field;
    while let Some(at) = rest.find(['\\', '{']) {
        text.push_str(&rest[..at]);
        rest = &rest[at..];
        let named = rest.strip_prefix('{').and_then(|r| r.split_once('}')).map(|(name, _)| name);
        let named = named.and_then(|name| names.iter().find(|(n, _)| n == name));
        let (len, meant) = if let Some((name, value)) = named {
            (name.len() + 2, value.as_str())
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
