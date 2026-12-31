// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU Lesser General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU Lesser General Public License for more details.
//
// You should have received a copy of the GNU Lesser General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! A truncate to the size a file has gives it a new time (LEDGER SR10908), and a time that cannot be written does not fail the
//! truncate (SR10914).

use fatswap_core::{SECTOR, Touched, touch};
use std::cell::{Cell, RefCell};

const OFF: usize = 64;
const STAMP: (u16, u16) = (0x6000, 0x5a21);

/// The verb as the kernel's FAT backend has it: the size is right already, the touch is a note.
fn same_size(disk: &RefCell<[u8; SECTOR]>, stamp: (u16, u16), bad_read: bool, bad_write: bool, mine: bool) -> (Result<(), ()>, Touched<&'static str>) {
    let t = touch(
        OFF,
        stamp,
        |b| if bad_read { Err("read") } else { b.copy_from_slice(&disk.borrow()[..]); Ok(()) },
        |_| mine,
        |b| if bad_write { Err("write") } else { disk.borrow_mut().copy_from_slice(b); Ok(()) },
    );
    (Ok(()), t)
}

#[test]
fn a_time_that_cannot_be_written_does_not_fail_the_truncate() {
    let old: [u8; SECTOR] = core::array::from_fn(|i| i as u8);
    for (stamp, r, w, mine, want) in [
        (STAMP, true, false, true, Touched::Missed("read")),
        (STAMP, false, true, true, Touched::Missed("write")),
        (STAMP, false, false, false, Touched::Moved),
        ((0, 0), true, true, true, Touched::NoClock),
    ] {
        let disk = RefCell::new(old);
        assert_eq!(same_size(&disk, stamp, r, w, mine), (Ok(()), want));
        assert_eq!(*disk.borrow(), old);
    }
}

#[test]
fn only_the_four_bytes_of_the_time_change() {
    let old: [u8; SECTOR] = core::array::from_fn(|i| i as u8);
    let disk = RefCell::new(old);
    assert_eq!(same_size(&disk, STAMP, false, false, true).1, Touched::Given);
    let changed: Vec<usize> = (0..SECTOR).filter(|i| disk.borrow()[*i] != old[*i]).collect();
    assert_eq!(changed, vec![OFF + 22, OFF + 23, OFF + 24, OFF + 25]);
}

#[test]
fn a_slot_past_the_sector_is_not_touched() {
    let asked = Cell::new(false);
    for off in [SECTOR - 31, SECTOR, usize::MAX] {
        assert_eq!(touch::<()>(off, STAMP, |_| { asked.set(true); Ok(()) }, |_| true, |_| Ok(())), Touched::Moved);
    }
    assert!(!asked.get());
}
