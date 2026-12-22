# STRIACUT (SR10301): the runs

All x86 QEMU, `UNAOS_TESTS_AT_BOOT= UNAOS_HDA=1 UNAOS_HDATONE=1 UNAOS_STRIA=1 UNAOS_QEMU_FULL=1 ./arroyo test 300`, tests typed over QMP,
the whole 300 s wall. Files hold the lines of the named tags, taken from the serial log. The host carried other builds (load 14 to 22).

| file | tree | typed | what it printed |
|---|---|---|---|
| x86-landing1.txt | 411595e49 | stria | `STRIA: end -> FAIL` film_reason=pace edl_reason=face-write |
| x86-landing2-nowc.txt | cac46fb8c | stria, sinkall, playwav | the same two reasons, sound=8/8; sinkall NOT-FOUND; PLAYWAV PASS |
| x86-landing2-wc.txt | a2840942f, `UNAOS_WC=1` | stria, sinkall, pumphda, playwav | `FAIL` film_reason=pace edl_reason=sound (one -EIO on TEST.OGG), face-no-folder; sinkall NOT-FOUND; PUMPHDA PASS, PLAYWAV PASS |

Not shown by those three runs: `:: SINKALL:`, the face leg, every aarch64 image.

## Round 2: a native UnaFS root

`UNAOS_LUMEN=1 UNAOS_WITNESS=1 UNAOS_CENSUS=1 UNAOS_INSTALLDEMO=1 UNAOS_WC=1 UNAOS_LOGIN=1 UNAOS_QUARRY=1 UNAOS_NVME=1 UNAOS_UNAFS=1
UNAOS_HDA=1 UNAOS_HDATONE=1 UNAOS_STRIA=1 UNAOS_NOSRC=1`: `./arroyo esp-x86`, its card on the NVMe (`UNAOS_NVME_DISK`), `./arroyo test`, the
first-user form and the tests typed over QMP. arroyo's own rc is 1 in every run: its fault scan stops on other fixtures' FAIL
lines (USBSTOR, INPUTSTALL, S5DRAIN, VUGPERF), not looked into here.

| file | tree | load at launch | what it printed |
|---|---|---|---|
| x86-native1.txt | 36de116ef | 20.5 | in the middle of the flight test list: `end -> UNSHOWN film=PASS edl_reason=face-no-folder`; the copy into the home refused `-5` while the volume restarted transactions on Busy (048c31b11 is the cure) |
| x86-native2.txt | 048c31b11 | 20.5 | `end -> PASS … face=11/11 save=ok export=ok`; Quick Look's picture in 4.4 s, the panel behind Quarry (1d33c177f); F8 and F7 delivered |
| x86-native3.txt | 1d33c177f | 11.1 | Quick Look in front, picture in 1.3 s; `SINKALL … direct_writes=1 -> FAIL` (c56c8bcfe); `stria` unknown at the prompt (QUEUE BARENATIVE) |
| x86-native4.txt | c56c8bcfe | 11.2 | no root: the docs were edited between the card and the lane, so the build stamps differed. `SINKALL direct_writes=0 slider_ms=30 -> FAIL` (fb15e882d) |
| (no file) | fb15e882d | 16.5 | nothing: the SD image kept the user of the run before, so the login form was another one |
| x86-native6.txt | fb15e882d | 22.0 | `end -> PASS`, `SINKALL -> PASS`, an export to one file (`/home/una/cut.mp4`, 255458 bytes) |
| x86-native7.txt | 120067c72 | 12.8 | round 3: `end -> PASS`, `SINKALL -> PASS`; opening /system/test-f, 17 files' facts by the kernel and 11 films' and sounds' by STRIA.ELF one at a time (`[attrfacts] … by=stria`), the counts those of x86-native6; a Quick Look in the middle went first (`[quarry] poster … ms=599`); TEST.OGG `dur_ms=350` in the player (0 before) |
