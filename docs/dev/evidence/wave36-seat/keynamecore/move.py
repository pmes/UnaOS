# KEYNAMECORE (SR1399): MOVE (not copy) the key-name items out of timeline_core::keys into keyname_core, verbatim.
import os
W='/home/user/exec/striahostroads/'
K=W+'unaos/libs/media/timeline_core/src/keys.rs'
L=open(K).read().split('\n')
def rng(a,b,first,last):
    assert L[a-1].startswith(first),(a,L[a-1]); assert L[b-1]==last,(b,L[b-1]); return L[a-1:b]
A=rng(40,74,'/// The Ctrl modifier bit','}')
B=rng(438,459,'/// Each named key:','];')
C=rng(527,571,'/// The letters whose Ctrl fold','}')
assert L[74]=='' and L[459]=='' and L[571]==''
# the chord bytes become pub in the new crate (private in timeline_core::keys through a private import)
C2=[l.replace('const CTRL_','pub const CTRL_',1) if l.startswith('const CTRL_') else l for l in C]
assert sum(l.startswith('pub const CTRL_') for l in C2)==5
head='''// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! KEYNAMECORE (LEDGER SR1399) — the names of keys as a ring-3 program receives them.
//!
//! CHARTER: Stria — shared-core (BP-handlers-4). THE CONTRACT, in one place: the byte table here ([`NAMED`]'s ring bytes,
//! the Ctrl chord bytes, [`ring_byte`] / [`ring_key`]) IS what the kernel hands a ring-3 program on its key read (the
//! kernel keyboard fold's bytes, `drivers/xhci/mod.rs` `hid_key_ascii`); a change to it is an ABI change. A program reads
//! a byte with [`ring_key`]: `Key::Char(c)` with modifiers 0 is one character, `Key::Named(n)` is a named key whose GTK
//! name is its [`NAMED`] row's, and a chord carries [`CTRL`] (the fold sends no Alt / Meta / Shift chord byte).
//!
//! Moved, not copied, out of `timeline_core::keys` (keys.rs at 5e8fc91f8, lines 40-74, 438-459, 527-571); `timeline_core::keys`
//! re-exports every public name under its old path, so Stria, its faces and the kernel Player read them as before; the bench's
//! ring-3 CAD program links this crate alone. `#![no_std]`, no alloc, `#![forbid(unsafe_code)]`, no dependencies.

#![no_std]
#![forbid(unsafe_code)]
'''
src=head+'\n'+'\n'.join(A)+'\n\n'+'\n'.join(B)+'\n\n'+'\n'.join(C2)+'\n'
os.makedirs(W+'unaos/libs/sys/keyname_core/src',exist_ok=True); os.makedirs(W+'unaos/libs/sys/keyname_core/tests',exist_ok=True)
open(W+'unaos/libs/sys/keyname_core/src/lib.rs','w').write(src)
imp=['// KEYNAMECORE (LEDGER SR1399): the modifier bits, `Named`, `Key`, `NAMED`, the chord bytes, `ring_byte` and `ring_key` live in',
     '// keyname_core (the names of keys as a ring-3 program receives them); re-exported here under their old paths.',
     'pub use keyname_core::{ALT, CTRL, META, SHIFT, Key, Named, NAMED, ring_byte, ring_key};',
     'use keyname_core::CTRL_SHARED;']
# cut from the bottom up so the line numbers hold
new=L[:526]+L[572:]          # C: 527-571 and the blank after it
new=new[:437]+new[460:]      # B: 438-459 and the blank after it
new=new[:39]+imp+new[75:]    # A: 40-74 and the blank after it, the imports in their place (a blank line follows: old 76)
open(K,'w').write('\n'.join(new))
print('ok', len(L), '->', len(new))
