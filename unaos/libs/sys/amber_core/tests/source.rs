// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// INSTALLSOURCE (SR10491): the machine never picks the disk UnaOS is copied from.

use amber_core::source::{choose, offer, Disk, Holds, Refusal};

fn d(token: &str, name: &str, holds: Holds) -> Disk {
    Disk { token: token.into(), name: name.into(), holds }
}

#[test]
fn a_stick_does_not_go_before_the_card() {
    let v = [d("usb-1", "usb Planted", Holds::UnaOS), d("sdhc-2", "sdhc Mine", Holds::UnaOS)];
    let Err(Refusal::Choose(list)) = choose(&v, None) else { panic!("picked by itself") };
    assert_eq!(list, v);
    assert_eq!(choose(&v, Some("sdhc-2")), Ok(1));
    assert_eq!(choose(&v, Some("usb-1")), Ok(0));
    let said = Refusal::Choose(list).to_string();
    assert!(said.contains("--from usb-1 (usb Planted)") && said.contains("--from sdhc-2 (sdhc Mine)"), "{said}");
}

#[test]
fn one_disk_is_shown_and_not_taken() {
    let v = [d("usb-1", "usb Stick", Holds::UnaOS), d("ahci0-0", "ahci0 Data", Holds::Other)];
    assert_eq!(offer(&v), Ok(vec![0]));
    assert!(matches!(choose(&v, None), Err(Refusal::Choose(l)) if l.len() == 1));
    assert_eq!(choose(&v, Some("usb-1")), Ok(0));
}

#[test]
fn an_unreadable_disk_stops_the_install() {
    let v = [d("usb-1", "usb Stick", Holds::UnaOS), d("", "usb1 Mute", Holds::Unreadable)];
    for want in [None, Some("usb-1"), Some("")] {
        let e = choose(&v, want).unwrap_err();
        assert!(e.to_string().starts_with("cannot be read: usb1 Mute. Take it out"), "{e}");
    }
    assert_eq!(choose(&v[1..], None), Err(Refusal::Unreadable(vec!["usb1 Mute".into()])));
}

#[test]
fn a_swapped_disk_is_not_the_chosen_one() {
    let v = [d("usb-9", "usb Stick", Holds::UnaOS)];
    assert_eq!(choose(&v, Some("usb-1")), Err(Refusal::Changed));
    assert_eq!(choose(&[], Some("usb-1")), Err(Refusal::Nothing));
    // two disks that answer to one name: neither is taken
    let twin = [v[0].clone(), v[0].clone()];
    assert_eq!(choose(&twin, Some("usb-9")), Err(Refusal::Changed));
    // a disk without UnaOS cannot be named either
    let v = [d("usb-1", "usb Stick", Holds::UnaOS), d("usb1-2", "usb1 Photos", Holds::Other)];
    assert_eq!(choose(&v, Some("usb1-2")), Err(Refusal::Changed));
}
