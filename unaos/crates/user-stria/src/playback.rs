// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIACUT (LEDGER SR10301): the menu "Playback" this program publishes on the bar (`BUS_VERB_MENU_PUBLISH`), and by it the
// program's word on whether it plays. The kernel's video/mediakeys.rs reads the rows' ids: a media key (F7, F8, F9, a
// headset's button) comes back as a pick of the row it means, so it types nothing into an open text line, and a silent
// film is playing to the glass and to the headset although it has no sound stream.
//
//   Playback:  Play | Pause (the one the state allows) ; Go to Start ; Go to End

use una_abi::{MenuWireItem, BUS_VERB_MENU_CLEAR, BUS_VERB_MENU_PUBLISH, MENU_FLAG_SUBMENU, MENU_HDR_LEN, MENU_ITEM_LEN, MENU_WIRE_VERSION};

/// The rows' ids. HAND-KEPT PAIR with the kernel's video/mediakeys.rs.
const PLAY: u32 = 0x4D4B_0001;
const PAUSE: u32 = 0x4D4B_0002;
const TO_START: u32 = 0x4D4B_0003;
const TO_END: u32 = 0x4D4B_0004;
/// The title's id.
const TITLE: u32 = 0x4D4B_0000;
/// How long a publish the kernel had no room for just then waits to be asked again.
const AGAIN_MS: u64 = 250;

/// What a picked row asks for.
pub enum Pick {
    Playing(bool),
    /// To the start (`false`) or the end (`true`).
    Edge(bool),
}

/// The row `id` of the menu, or `None` (another menu's).
pub fn picked(id: u32) -> Option<Pick> {
    match id {
        PLAY => Some(Pick::Playing(true)),
        PAUSE => Some(Pick::Playing(false)),
        TO_START => Some(Pick::Edge(false)),
        TO_END => Some(Pick::Edge(true)),
        _ => None,
    }
}

/// What the kernel was told last (`None`: nothing is open, no menu), and when it may be asked again.
#[derive(Default)]
pub struct Menu {
    told: Option<bool>,
    again: u64,
}

impl Menu {
    /// Say the state once each time it changes: `None` nothing open, else whether it plays.
    pub fn tell(&mut self, now: u64, state: Option<bool>) {
        if state == self.told || now < self.again {
            return;
        }
        let r = match state {
            None => vein_ring3::bus::ask(BUS_VERB_MENU_CLEAR, &[], &mut []),
            Some(on) => {
                let rows = [
                    MenuWireItem::new(TITLE, 0, MENU_FLAG_SUBMENU, b"Playback"),
                    if on { MenuWireItem::new(PAUSE, TITLE, 0, b"Pause") } else { MenuWireItem::new(PLAY, TITLE, 0, b"Play") },
                    MenuWireItem::new(TO_START, TITLE, 0, b"Go to Start"),
                    MenuWireItem::new(TO_END, TITLE, 0, b"Go to End"),
                ];
                let mut body = [0u8; MENU_HDR_LEN + 4 * MENU_ITEM_LEN];
                (body[0], body[1]) = (MENU_WIRE_VERSION, rows.len() as u8);
                for (at, r) in body[MENU_HDR_LEN..].chunks_exact_mut(MENU_ITEM_LEN).zip(&rows) {
                    at.copy_from_slice(&r.to_bytes());
                }
                vein_ring3::bus::ask(BUS_VERB_MENU_PUBLISH, &body, &mut [])
            }
        };
        match r {
            Err(una_abi::EAGAIN) => self.again = now + AGAIN_MS,
            Err(e) => {
                crate::Line::new(b":: STRIA: menu refused code=").dec(e).put(b" ::").wire();
                self.told = state; // a kernel without the verb is not asked each pass
            }
            Ok(_) => self.told = state,
        }
    }
}
