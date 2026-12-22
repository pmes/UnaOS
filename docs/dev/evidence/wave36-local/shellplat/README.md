# SHELLPLAT "Elessar" evidence (LEDGER SR10297)

| file | what it is |
|---|---|
| x86.txt | the x86 login lane at the code tip 4f0fa5173: fixture lines and the program's wire |
| x86-base.txt | the same lane at 1077e7560 and at ead218435: every FAIL name of base and tip, and how far each is explained |
| pi.txt | the Pi image at the same tip, booted by hand in raspi4b, and its FAIL lines |
| gored.txt | three mutated kernels (two x86, one Pi), the pin gate, the mutations, and the fields never seen red |
| typecheck.txt | rc and feature list of the thirteen sets; host tests |

Runs before the tip that failed and what they led to: e90202950 on the Pi (the postbox leg panicked: it read a queue it held),
ac06a8189 on the Pi (PASS with no font, so blank cards: the bitmap face and the `words=` leg), 5b37fa4ab and c50e041c8 on x86
(the root bound after the fixtures: `register_root`, then the wait for `/apps`), b1ca37a21 on x86 (a post no longer in the
journal still took a card's turn; the font reader gave up on a busy stick).

## Departures from DESIGN.md and CONDITIONS-R3.md

1. S1: `INPUT_EV_ALL` and `BUS_VERB_ALL` in una-abi are not edited (the task allowed the tail block only).
2. The event and post encoders are in `notice_core`, not una-abi.
3. A child of a program in the desktop slot inherits the desktop principal.
4. Only the OVERLAY band exists; BACKGROUND and EDGE answer -EINVAL until a cut needs them.
5. `MORE = 0x100` on a layer op holds a move until the next one; the bit is in `notice_core`, not una-abi.
6. Layers are clamped below the menu bar; pixels of a layer that is not opaque blend over the wallpaper veil.
7. On x86 a secondary-button press does not go to a layer. On aarch64 motion is told once per pump pass.
8. No timer thread: the program polls every 16 ms while something is timed, and sleeps until woken otherwise.
9. The POST event carries the seq only; DISPLAY carries look and clock; rules are read by PREF_GET per new post, so there is
   no PREF_CHANGED road; there are no lock and unlock events (the kernel refuses while locked).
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
