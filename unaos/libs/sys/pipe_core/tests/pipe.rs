// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! PIPECORE's rules, one test each, then real threads that sleep and wake as the kernel's callers do.
use pipe_core::{End, Pipe, Read, Ready, WHOLE, Write};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

const RING: usize = 3 * WHOLE;

fn pipe() -> Pipe {
    Pipe::new(vec![0; RING].into()).expect("a ring that holds a whole write")
}

/// Every byte there is now.
fn drain(p: &mut Pipe) -> Vec<u8> {
    let (mut all, mut b) = (Vec::new(), [0; 1000]);
    while let Read::Got(n) = p.read(&mut b) {
        all.extend(&b[..n]);
    }
    all
}

#[test]
fn bytes_come_out_in_order_across_the_edge_of_the_ring() {
    let mut p = pipe();
    let mut next = 0u32;
    for round in 1..200usize {
        let sent: Vec<u8> = (0..round * 37 % WHOLE + 1).map(|_| { next += 1; next as u8 }).collect();
        assert_eq!(p.write(&sent), Write::Took(sent.len()));
        assert_eq!(drain(&mut p), sent);
    }
}

#[test]
fn any_bytes_pass() {
    let mut p = pipe();
    let all: Vec<u8> = (0..=255).collect();
    assert_eq!(p.write(&all), Write::Took(256));
    assert_eq!(drain(&mut p), all);
}

#[test]
fn a_full_pipe_makes_the_writer_wait_and_keeps_every_byte() {
    let mut p = pipe();
    assert_eq!(p.write(&[7; RING + 5]), Write::Took(RING));
    assert_eq!(p.write(&[8]), Write::Wait);
    assert_eq!(p.read(&mut [0]), Read::Got(1));
    assert_eq!(p.write(&[8]), Write::Took(1));
    let all = drain(&mut p);
    assert_eq!((all.len(), all[RING - 2], all[RING - 1]), (RING, 7, 8));
}

#[test]
fn a_short_write_is_never_split_and_a_long_one_says_how_much() {
    let mut p = pipe();
    assert_eq!(p.write(&[1; RING - 10]), Write::Took(RING - 10));
    assert_eq!(p.write(&[2; 11]), Write::Wait);
    assert_eq!(p.write(&[2; WHOLE + 1]), Write::Wait);
    assert_eq!(p.write(&[2; 10]), Write::Took(10));
    assert_eq!(drain(&mut p).len(), RING);
    assert_eq!(p.write(&[3; RING * 2]), Write::Took(RING));
}

#[test]
fn the_end_comes_after_the_last_byte_and_the_last_writer() {
    let mut p = pipe();
    assert_eq!(p.read(&mut [0]), Read::Wait);
    assert!(p.dup(End::Write));
    assert_eq!(p.write(b"ab"), Write::Took(2));
    assert!(!p.close(End::Write));
    assert_eq!(p.read(&mut [0]), Read::Got(1));
    assert!(p.close(End::Write));
    assert_eq!(p.read(&mut [0; 9]), Read::Got(1));
    assert_eq!(p.read(&mut [0]), Read::End);
    assert_eq!(p.read(&mut [0]), Read::End);
    assert!(!p.unheld());
    assert!(p.close(End::Read));
    assert!(p.unheld());
}

#[test]
fn a_writer_without_a_reader_is_told_even_when_the_pipe_is_full() {
    let mut p = pipe();
    assert_eq!(p.write(&[1; RING]), Write::Took(RING));
    assert!(p.dup(End::Read));
    assert!(!p.close(End::Read));
    assert_eq!(p.write(&[1]), Write::Wait);
    assert!(p.close(End::Read));
    assert_eq!(p.write(&[1]), Write::Broken);
}

#[test]
fn a_closed_end_does_not_come_back() {
    let mut p = pipe();
    assert!(p.close(End::Write));
    assert!(!p.dup(End::Write));
    assert!(!p.close(End::Write));
    assert_eq!(p.read(&mut [0]), Read::End);
}

#[test]
fn bytes_that_were_only_looked_at_are_still_there() {
    let mut p = pipe();
    assert_eq!((p.look(), p.peek(&mut [0; 4])), (Read::Wait, (0, 0)));
    assert_eq!(p.write(b"abcd"), Write::Took(4));
    let (mut a, mut b) = ([0; 3], [0; 2]);
    let ((at_a, n_a), (at_b, n_b)) = (p.peek(&mut a), p.peek(&mut b));
    assert_eq!((&a, n_a, &b, n_b, p.look()), (b"abc", 3, b"ab", 2, Read::Got(4)));
    assert!(p.take(at_b, n_b));
    assert!(!p.take(at_a, n_a)); // the other reader was first
    assert_eq!(p.write(b"xyz"), Write::Took(3));
    assert!(!p.take(at_a, n_a));
    assert_eq!(drain(&mut p), b"cdxyz");
}

#[test]
fn nothing_asked_is_nothing_done() {
    let mut p = pipe();
    assert_eq!(p.read(&mut []), Read::Got(0));
    assert_eq!(p.write(&[]), Write::Took(0));
}

#[test]
fn ready_says_what_the_call_would_do() {
    let mut p = pipe();
    let at = |now, over| Ready { now, over };
    assert_eq!((p.ready(End::Read), p.ready(End::Write)), (at(false, false), at(true, false)));
    assert_eq!(p.write(&[1; RING - WHOLE + 1]), Write::Took(RING - WHOLE + 1));
    assert_eq!((p.ready(End::Read), p.ready(End::Write)), (at(true, false), at(false, false)));
    assert!(p.close(End::Read));
    assert_eq!(p.ready(End::Write), at(true, true));
    assert!(p.close(End::Write));
    assert_eq!(p.ready(End::Read), at(true, true));
}

#[test]
fn a_ring_too_small_for_a_whole_write_is_refused() {
    assert!(Pipe::new(vec![0; WHOLE - 1].into()).is_none());
}

/// The kernel's side in small: the lock, and a place to sleep at each end.
struct Shared {
    pipe: Mutex<Pipe>,
    readers: Condvar,
    writers: Condvar,
}

impl Shared {
    fn new() -> Arc<Shared> {
        Arc::new(Shared { pipe: Mutex::new(pipe()), readers: Condvar::new(), writers: Condvar::new() })
    }
    fn write(&self, bytes: &[u8]) -> Result<usize, ()> {
        let mut p = self.pipe.lock().unwrap();
        loop {
            match p.write(bytes) {
                Write::Took(n) => {
                    self.readers.notify_all();
                    return Ok(n);
                }
                Write::Broken => return Err(()),
                Write::Wait => p = self.writers.wait(p).unwrap(),
            }
        }
    }
    fn read(&self, out: &mut [u8]) -> usize {
        let mut p = self.pipe.lock().unwrap();
        loop {
            match p.read(out) {
                Read::Got(n) => {
                    self.writers.notify_all();
                    return n;
                }
                Read::End => return 0,
                Read::Wait => p = self.readers.wait(p).unwrap(),
            }
        }
    }
    fn close(&self, end: End) {
        if self.pipe.lock().unwrap().close(end) {
            match end {
                End::Read => self.writers.notify_all(),
                End::Write => self.readers.notify_all(),
            }
        }
    }
}

#[test]
fn two_writers_and_a_slower_reader_lose_nothing_and_mix_no_line() {
    let s = Shared::new();
    assert!(s.pipe.lock().unwrap().dup(End::Write));
    const LINES: usize = 3000;
    let writers: Vec<_> = (0..2usize)
        .map(|w| {
            let s = s.clone();
            thread::spawn(move || {
                for i in 0..LINES {
                    let line = format!("{w} {i} {}\n", "x".repeat(i % 700));
                    assert_eq!(s.write(line.as_bytes()), Ok(line.len()));
                }
                s.close(End::Write);
            })
        })
        .collect();
    let (mut all, mut b) = (Vec::new(), [0; 777]);
    loop {
        match s.read(&mut b) {
            0 => break,
            n => all.extend(&b[..n]),
        }
    }
    writers.into_iter().for_each(|t| t.join().unwrap());
    let mut next = [0; 2];
    for line in String::from_utf8(all).unwrap().lines() {
        let mut words = line.split(' ');
        let mut number = || words.next().unwrap().parse::<usize>().unwrap();
        let (w, i) = (number(), number());
        assert_eq!((i, words.next().unwrap().len()), (next[w], i % 700));
        next[w] += 1;
    }
    assert_eq!(next, [LINES; 2]);
}

#[test]
fn closing_an_end_wakes_who_sleeps_at_the_other() {
    let s = Shared::new();
    let reader = { let s = s.clone(); thread::spawn(move || s.read(&mut [0])) };
    s.close(End::Write);
    assert_eq!(reader.join().unwrap(), 0);

    let s = Shared::new();
    assert_eq!(s.write(&[0; RING]), Ok(RING));
    let writer = { let s = s.clone(); thread::spawn(move || s.write(&[0])) };
    s.close(End::Read);
    assert_eq!(writer.join().unwrap(), Err(()));
}
