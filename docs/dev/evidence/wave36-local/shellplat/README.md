# SHELLPLAT "Elessar" evidence (LEDGER SR10297)

| file | what it is |
|---|---|
| x86.txt | the x86 login lane after the focused read of 09a788d57 (8c4649129): a slow submit, Log Out with a submit in flight, one person's login, start, Log Out, another person's login |
| x86-base.txt | the lane at 1077e7560, ead218435 and 4f0fa5173 (before the review): every FAIL name of base and tip, and how far each is explained |
| pi.txt | the Pi image at 245dcf9a7, booted by hand in raspi4b, its FAIL lines and its deepest kernel stacks |
| gored.txt | one x86 kernel after the focused read of 09a788d57, three after the review of d20f456d0, eight kernels with one mutation each (after the first review), the three with several (before it), the pin gate, and the fields never seen red |
| typecheck.txt | rc and feature list of the thirteen sets; host tests |

Runs before the tip that failed and what they led to: e90202950 on the Pi (the postbox leg panicked: it read a queue it held),
ac06a8189 on the Pi (PASS with no font, so blank cards: the bitmap face and the `words=` leg), 5b37fa4ab and c50e041c8 on x86
(the root bound after the fixtures: `register_root`, then the wait for `/apps`), b1ca37a21 on x86 (a post no longer in the
journal still took a card's turn; the font reader gave up on a busy stick).

After the review of ced2eab78 the clean x86 login lane ran five times, not once: at 6a28e55a2's first form (`tests elessar` ran beside
`tests pathauth`, whose sessions ended the program), at its second (the machine's own posts among the counted ones; a late
password worker cleared a newer submit's flag, 86f1a2bd6) and at 2e12d30a0 (the login leg PASS; `tests elessar` met the boot's
backlog, 73bcdd467), at 4d3ee1d9f (the login leg PASS; the test now released late and a new card inherited the old card's grab,
265d78dc3) and at 265d78dc3, the code tip. The clean Pi image ran three times: at 73bcdd467, at 4d3ee1d9f (the lost release,
3aaa7c279, found in two mutated boots) and at 265d78dc3. One mutated x86 boot stopped at the LOCKXCORE fixture and was run again.
BIGWIN was red once (`edge=fail`, the lane at 2e12d30a0) and green in the lanes before and after it; not explained.

FAIL names of the clean lane that the base (1077e7560) does not have: DOCKGONE and DOCKRUN (x86-base.txt), PUMPWEDGE (core 2 held
masked by a UDP receive: QUEUE), and LOGINFURN: it counts LOGIN-PRESS's own 64x64 stand-in window now that the lane's sign-ins
land. Green now and red there: LOGIN-SCREEN, LOGIN-CONTROL, LOGOUT, BEZEL, TOASTCAP, BIGWIN. LOGIN-PRESS, SCREENLOCK and
FIRSTBOOT-LOGIN get past the sign-in now and fail further on; SCREENLOCK's `wrong=ACCEPTED` is its label for "not refused as
expected": its Tab reaches the power row, so no password was submitted at all.

After the review of d20f456d0 four x86 lanes and one Pi boot ran (the budget): kernels a, b and c of gored.txt and the clean lane.
Kernel b gave no result: the lane stopped at a deadlock between the usb-pump and a ring-3 UDP receive on one core (QUEUE; not this
job's code), so its two mutations shared kernel c with two more. The clean lane can meet the same deadlock; it did not. Lane a also
showed DOCKRUN `quit=no`, a card opening in the closed window's row: the test's order, cured in 245dcf9a7. FAIL names of the clean
lane: none that 265d78dc3 did not have, DOCKGONE and DOCKRUN gone.
The Pi boot: ELESSAR, POSTBOX and LAYERS PASS; one FAIL that 265d78dc3 did not have, MEMROOM `elf=`: its leg counts the whole pool and
the desktop program's card opened inside it (QUEUE).

After the focused read of 09a788d57 one clean and two mutated x86 lanes ran, no Pi boot. The first mutated lane stopped at the same
network deadlock, under the SOCK-4 fixture, before the login leg; the coordinator allowed a second with the SOCK fixtures and the
resolver out of that copy. The clean lane has two FAIL names that the one at 245dcf9a7 did not. BIGWIN `edge=fail`, by reading: the window is
measured against a work area that `tests pathauth`'s own logins, beside it, change by a bar's height; red in 3 of the 17 earlier
lanes that ran it, and in both clean3 and the first mutated lane here (QUEUE). STARFIELD: the scene took 423 ms, its bound is
400; another QEMU ran on the machine, and the lane before it was 280.

## Departures from DESIGN.md and CONDITIONS-R3.md

1. S1: `INPUT_EV_ALL` and `BUS_VERB_ALL` in una-abi are not edited (the task allowed the tail block only).
2. The event and post encoders are in `notice_core`, not una-abi.
3. A child of a program in the desktop slot inherits the desktop principal.
4. Only the OVERLAY band exists; BACKGROUND and EDGE answer -EINVAL until a cut needs them.
5. `MORE = 0x100` on a layer op holds a move until the next one; the bit is in `notice_core`, not una-abi.
6. Layers are clamped below the menu bar; pixels of a layer that is not opaque blend over the wallpaper veil.
7. On x86 a secondary-button press does not go to a layer. On aarch64 motion is told once per pump pass.
8. No timer thread: the program polls every 16 ms while something is timed, and sleeps until woken otherwise.
9. The POST event carries the seq only; DISPLAY carries facts (panel, scale, ppi, work area, look, clock); the program reads the
   rules with one PREF_LIST per new post, so there is no PREF_CHANGED road; there are no lock and unlock events (the kernel
   refuses while locked).
10. The hang watch counts frames taken, not calls.
11. A refused image is judged again at every session open, not once per boot.
12. An absent image counts as missing only when `/apps` can be read; before that the start asks again for 120 s.
13. The pin gate is one script (`scripts/elessar-pin.sh`) called after the last staging step of each recipe.
14. POST_LIST has a picture form (`POST_ICON`) for a post's icon.
15. The whole program landed with S5; it was sent nothing before S6.
16. `video::bezel` stays as a one-line name for the guarded player.rs.
17. `tests elessar` lets the fourth post in by a press on the first card's button; its read-back covers opaque points only.
18. The program carries the kernel's bitmap face for a volume with no fonts.
19. Fixtures on aarch64 register from `wmcap::service` (raspi4b's loop has no users service).
20. The kernel did not shrink by the 430 to 580 lines condition C9 expects: see the ledger row.
21. After the review: `OP_RULES` (op 64), `EV_CHOICE` (event 64) and `POPUP` (0x200) are private words of the kernel and this one
    program in `notice_core::wire`, not una-abi (the task allowed the tail block only); compile-time asserts in `wmcap.rs` keep
    them clear of una-abi's.
22. After the review: Settings stores a choice itself and tells the program; the program holds the rules and stores nothing.
23. After the review: `[notify] show` and `[bezel] show` do not carry the old `focus=`, `src=` and `by=` fields, which the program
    cannot know; `[notify] switch from=center to=` is printed by the kernel's `layers.rs`.
24. After the review: review items 9 and 11 are one commit (83d915ca9): the restored behaviour lives in the code that moved.
25. After the review of d20f456d0: a password worker does not hand its session to the render task to open; it claims its submit's number
    and opens it itself, so the slow opening stays off the render task. A submit that has claimed is waited for past the 15 s.
26. After the review of d20f456d0: "Open Trash" is a QUEUE row (Quarry's own reads take an `Actor` on exec-quarryprincipal).
27. After the focused read: Log Out leaves alone a submit that has begun to open a session (nobody was logged in then): its person
    typed a right password and is signed in.
28. After the focused read: whether an alert is kept is said by its producer, not by its title: "Storage read-only" is also what
    a failed save says, each time.
