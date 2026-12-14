# x86-vugcad.spec — VUGF2 C6 (DESIGN §R2.9, §R3.3; BUILD SPLIT part 1): Vug's UnaOS face, VUGCAD.ELF, its selftest
# in one process on a logged-in session over the native UnaFS root.
#
#   QEMU gate:  UNAOS_LOGIN=1 UNAOS_LOGINST=1 UNAOS_UNAFS=1 UNAOS_VUGCADTYPIST=1 ./arroyo test <secs>
#               -> target/serial.log; the typist's transcript is target/vugcad-typist.log (it echoes the login
#               fixture's pair: it is never copied into docs/dev/evidence).
#
# The typist holds on `[crispy] theme=` and `:: zeolite: resolver bound :53`, types `login <name> <password>`
# (the pair read by awk from fs/users.rs `boot2_login_entry`), holds on `logged in as`, then types
# `bg /apps/VUGCAD.ELF --selftest`. The selftest line ends the run (COMPLETE).
#
# WITHOUT K1 (the kernel's PATH_W_REPLACE arm) the line is SKIP, never PASS: the save leg must have seen -EINVAL (-22)
# and the "cannot save yet" sentence. Any other save answer without a landed save is FAIL. When K1 lands the save= field
# changes and this pin is re-measured. D1 (KEYNAMECORE) is in: the typed-key leg says keys=ok(t=<panel before, after t,
# after Ctrl+t, after t>); that field is NOT measured on any wire yet (no run since keyname_core landed).
COMPLETE :: VUGCAD: selftest .* -> (PASS|SKIP|FAIL) ::
REQUIRE \[vugcad\] window id=\d+ geom=\d+x\d+ stride=\d+ room=\d+ stack=262144
REQUIRE \[vugcad\] save path=/home/[^ ]+/vugcad-selftest\.vug bytes=\d+ -> -22 said="This system cannot save yet\. vugcad-selftest\.vug is unchanged\."
REQUIRE :: VUGCAD: selftest geom=\d+x\d+ stride=\d+ open=ok vol=11685\.84\d+ blit=ok drawn=\d+ wheel=ok\(.*\) pick=ok\(z=10\.0000\) keys=ok\(t=\d\d\d\d\) save=skip\(no-K1 einval=-22 said="This system cannot save yet\. vugcad-selftest\.vug is unchanged\."\) foot=\d+ peak=\d+ stack=262144 ms=\d+ -> SKIP ::
FORBID :: VUGCAD: selftest .* -> FAIL ::
FORBID :: VUGCAD: no window
FORBID \[vugcad\] refused cause=
