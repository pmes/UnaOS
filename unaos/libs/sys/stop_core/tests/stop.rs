// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

use stop_core::{Asked, Family, Next, Who};

type F = Family<8>;

/// Rows started one from the other: `(child, parent)`, life 1, pid 100 + row.
fn family(all: &[(usize, Option<usize>)]) -> F {
    let mut f = F::new();
    for &(c, up) in all {
        f.starts((c, 1), up.map(|u| (u, 1)));
        f.named((c, 1), 100 + c as u64);
    }
    f
}
/// Everybody `next` gives out before it waits.
fn all(f: &mut F) -> Vec<usize> {
    let mut v = vec![];
    while let Next::End((row, life), pid) = f.next() {
        assert_eq!((life, pid), (1, 100 + row as u64));
        v.push(row);
    }
    v
}
fn asked(told: usize, ending: usize, first: bool) -> Option<Asked> {
    Some(Asked { told, ending, first })
}

#[test]
fn a_program_and_all_its_descendants_and_nobody_else() {
    // 0 is the shell; 1 and 5 are its jobs
    let mut f = family(&[(0, None), (1, Some(0)), (2, Some(1)), (3, Some(2)), (4, Some(1)), (5, Some(0)), (6, Some(5)), (7, None)]);
    assert_eq!(f.ask((1, 1), |_| false), asked(0, 4, true));
    assert_eq!(all(&mut f), [1, 2, 3, 4]);
    assert_eq!(f.next(), Next::Wait);
    for r in 1..5 {
        f.gone((r, 1));
    }
    assert_eq!(f.next(), Next::Done);
}

#[test]
fn a_descendant_stays_one_when_those_between_have_ended() {
    let mut f = family(&[(0, None), (1, Some(0)), (2, Some(1)), (3, Some(2)), (4, Some(3))]);
    f.gone((2, 1));
    f.gone((3, 1));
    assert_eq!(f.ask((1, 1), |_| false), asked(0, 2, true));
    assert_eq!(all(&mut f), [1, 4]);
}

#[test]
fn the_children_of_a_job_that_ended_are_the_shells() {
    let mut f = family(&[(0, None), (1, Some(0)), (2, Some(1))]);
    f.gone((1, 1));
    assert_eq!(f.ask((1, 1), |_| false), None);
    assert_eq!(f.ask((0, 1), |_| false), asked(0, 2, true));
}

#[test]
fn a_new_program_in_an_old_row_is_not_the_old_one() {
    let mut f = family(&[(0, None), (1, Some(0)), (2, Some(1))]);
    f.gone((1, 1));
    f.starts((1, 2), None);
    assert_eq!(f.ask((1, 1), |_| false), None);
    assert_eq!(f.ask((1, 2), |_| false), asked(0, 1, true));
    f.gone((1, 1)); // late, and of the old one
    assert_eq!(f.next(), Next::Wait); // the new one has no pid yet
}

#[test]
fn each_by_its_own_rule_and_told_every_time() {
    let mut f = family(&[(1, None), (2, Some(1)), (3, Some(2))]);
    let mut told = vec![];
    let mut tell = |row| {
        told.push(row);
        row == 2
    };
    assert_eq!(f.ask((1, 1), &mut tell), asked(1, 2, true));
    assert_eq!(f.ask((1, 1), &mut tell), asked(1, 0, false));
    assert_eq!(told, [1, 2, 3, 2]);
    assert_eq!(all(&mut f), [1, 3]);
}

#[test]
fn a_child_started_by_an_ending_program_ends_and_one_of_a_told_program_lives() {
    let mut f = family(&[(1, None), (2, Some(1))]);
    f.ask((1, 1), |row| row == 2);
    assert_eq!(all(&mut f), [1]);
    f.starts((3, 1), Some((1, 1)));
    f.starts((4, 1), Some((2, 1)));
    assert_eq!(f.next(), Next::Wait); // 3 has no pid yet
    f.named((3, 1), 103);
    f.gone((1, 1));
    assert_eq!(all(&mut f), [3]);
    f.gone((3, 1));
    assert_eq!(f.next(), Next::Done);
}

#[test]
fn one_that_could_not_be_ended_is_given_out_again() {
    let mut f = family(&[(1, None), (2, Some(1))]);
    f.ask((1, 1), |_| false);
    f.take((1, 1));
    assert_eq!(f.next(), Next::End((2, 1), 102));
    assert_eq!(f.next(), Next::Wait);
    f.again((2, 1));
    assert_eq!(f.next(), Next::End((2, 1), 102));
}

#[test]
fn a_parent_nobody_named_is_one_the_kernel_started() {
    let mut f = F::new();
    let (shell, job): (Who, Who) = ((0, 7), (1, 3));
    f.starts(job, Some(shell));
    assert_eq!(f.ask(shell, |_| false), asked(0, 2, true));
}
