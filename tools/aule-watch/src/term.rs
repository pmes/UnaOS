// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! The terminal, through `stty` and a few codes every terminal knows. It is put back when [`Term`] is dropped, a panic included; for a
//! signal, which ends a program without that, `scripts/run-watch.sh` puts it back too.

use aule_core::keys::Key;
use aule_core::view::{Row, Tone};
use std::io::{self, IsTerminal, Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

fn stty(args: &[&str]) -> Option<String> {
    let out = Command::new("stty").args(args).stdin(Stdio::inherit()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Columns and rows.
pub fn size() -> Option<(usize, usize)> {
    let s = stty(&["size"])?;
    let (h, w) = s.split_once(' ')?;
    Some((w.parse().ok()?, h.parse().ok()?)).filter(|&(w, h): &(usize, usize)| w > 0 && h > 0)
}

pub struct Term {
    saved: String,
    colour: bool,
}

impl Term {
    pub fn open() -> Option<Term> {
        if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
            return None;
        }
        let term = Term { saved: stty(&["-g"])?, colour: std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty()) };
        stty(&["-icanon", "-echo", "-isig", "-ixon"])?;
        // The other screen, no cursor, no wrapping: a wide letter then never pushes a row down.
        print!("\x1b[?1049h\x1b[?25l\x1b[?7l\x1b[2J");
        io::stdout().flush().ok()?;
        Some(term)
    }

    pub fn draw(&self, rows: &[Row]) -> io::Result<()> {
        let mut s = String::from("\x1b[H");
        for (i, row) in rows.iter().enumerate() {
            if i > 0 {
                s.push_str("\r\n");
            }
            for span in &row.spans {
                s.push_str("\x1b[0");
                match span.tone {
                    Tone::Strong => s.push_str(";1"),
                    Tone::Dim => s.push_str(";2"),
                    Tone::Good if self.colour => s.push_str(";32"),
                    Tone::Bad if self.colour => s.push_str(";1;31"),
                    Tone::Warn if self.colour => s.push_str(";33"),
                    Tone::Live if self.colour => s.push_str(";36"),
                    _ => {}
                }
                if row.chosen {
                    s.push_str(";7");
                }
                s.push('m');
                s.push_str(&span.text);
            }
            s.push_str("\x1b[0m\x1b[K");
        }
        s.push_str("\x1b[J");
        let mut out = io::stdout().lock();
        out.write_all(s.as_bytes())?;
        out.flush()
    }
}

impl Drop for Term {
    fn drop(&mut self) {
        let mut out = io::stdout().lock();
        let _ = out.write_all(b"\x1b[0m\x1b[?7h\x1b[?25h\x1b[?1049l").and_then(|()| out.flush());
        stty(&[&self.saved]);
    }
}

/// Keys as they are pressed. The channel closes at Ctrl-C and when the terminal goes away.
pub fn keys() -> Receiver<Key> {
    let (bytes, input) = channel::<u8>();
    std::thread::spawn(move || {
        let mut buf = [0u8; 64];
        while let Ok(n @ 1..) = io::stdin().lock().read(&mut buf) {
            if buf[..n].iter().any(|&b| bytes.send(b).is_err()) {
                return;
            }
        }
    });
    let (send, keys) = channel();
    std::thread::spawn(move || decode(&input, &send));
    keys
}

fn decode(input: &Receiver<u8>, send: &Sender<Key>) {
    // The bytes of one key come together; an Esc that nothing follows is the key itself.
    let next = || input.recv_timeout(Duration::from_millis(40)).ok();
    while let Ok(b) = input.recv() {
        let key = match b {
            3 => return,
            b'\r' | b'\n' => Some(Key::Enter),
            8 | 127 => Some(Key::Back),
            0x1b => match next() {
                None => Some(Key::Back),
                Some(b'[' | b'O') => {
                    let mut code = Vec::new();
                    while let Some(c) = next() {
                        code.push(c);
                        if (0x40..=0x7e).contains(&c) || code.len() > 16 {
                            break;
                        }
                    }
                    sequence(&code)
                }
                Some(_) => None,
            },
            b' '..=b'~' => Some(Key::Char(char::from(b))),
            _ => None,
        };
        if key.is_some_and(|k| send.send(k).is_err()) {
            return;
        }
    }
}

fn sequence(code: &[u8]) -> Option<Key> {
    Some(match code {
        b"A" => Key::Up,
        b"B" => Key::Down,
        b"C" => Key::Right,
        b"D" => Key::Left,
        b"H" | b"1~" | b"7~" => Key::Home,
        b"F" | b"4~" | b"8~" => Key::End,
        b"5~" => Key::PageUp,
        b"6~" => Key::PageDown,
        b"P" | b"11~" => Key::Help,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_told_apart() {
        let (bytes, input) = channel();
        let (send, keys) = channel();
        for b in b"\x1b[A\x1b[6~l\r\x1bOP\x1b[99;99;99Zq\x7f\x03z" {
            bytes.send(*b).unwrap();
        }
        decode(&input, &send);
        drop(send);
        let got: Vec<Key> = keys.iter().collect();
        assert_eq!(got, [Key::Up, Key::PageDown, Key::Char('l'), Key::Enter, Key::Help, Key::Char('q'), Key::Back]);
    }
}
