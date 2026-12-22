# STRIACUT (SR10301): the runs

All x86 QEMU, `UNAOS_TESTS_AT_BOOT= UNAOS_HDA=1 UNAOS_HDATONE=1 UNAOS_STRIA=1 UNAOS_QEMU_FULL=1 ./arroyo test 300`, tests typed over QMP,
the whole 300 s wall. Files hold the lines of the named tags, taken from the serial log. The host carried other builds (load 14 to 22).

| file | tree | typed | what it printed |
|---|---|---|---|
| x86-landing1.txt | 411595e49 | stria | `STRIA: end -> FAIL` film_reason=pace edl_reason=face-write |
| x86-landing2-nowc.txt | cac46fb8c | stria, sinkall, playwav | the same two reasons, sound=8/8; sinkall NOT-FOUND; PLAYWAV PASS |
| x86-landing2-wc.txt | a2840942f, `UNAOS_WC=1` | stria, sinkall, pumphda, playwav | `FAIL` film_reason=pace edl_reason=sound (one -EIO on TEST.OGG), face-no-folder; sinkall NOT-FOUND; PUMPHDA PASS, PLAYWAV PASS |

Not shown by any run: `:: SINKALL:`, the face leg (keys, drags, save, export), and every aarch64 image.
