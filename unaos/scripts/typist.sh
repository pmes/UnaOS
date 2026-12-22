#!/bin/bash
# typist.sh — CHARTER: build tooling (no handler domain): the ONE QMP typist the QEMU lanes source. Lifted verbatim from
# twoboot.sh by ZENBOOKLANETYPED (zenbook-ledger Z16); KEYBOOT4 (rmbp-ledger B864) made it phases. Sourced by
# scripts/twoboot.sh (boots 1, 3, 4) and arroyo's `test_zenbook` (the first-user form, then six typed `tests <verb>` lines).
# The caller sets TYPIST_PORT (the QMP port it put in UNAOS_QEMU_EXTRA) and TYPIST_LOG (the serial capture the markers are
# read from); `typist_start` leaves the typist's pid in $typist. Its transcript goes to <out log>, BESIDE the capture.
TYPIST_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"   # qmp_type.py's directory (this file's own)

# --- the typist (KEYBOOT4 B864: one function over PHASES; boot 1's phase is the TWOBOOT typist's keys, unchanged) ------
# qmp_type.py's Qmp/connect/wait_for_marker/qcode, imported by path (the module's main() is guarded), plus the keys its
# --text cannot spell (Tab, Enter). Its connect waits out the build; each phase's marker wait is the boot's cap. A phase is
# `<marker>|<label>|<keys>`: keys are space-separated, `t:<text>` one key per character, anything else a QMP qcode.
# ZENBOOKLANETYPED (Z16): an optional 4th field `|<done>` — after the keys the typist waits (up to the cap) for <done>
# instead of the screen's key-taken line, and stops the chain if it never comes; three-field phases are unchanged.
# READSIDE5 (SR10256 round 5): a marker or done field may be `N*<text>` (the text at least N times), a done field
# `+N*<text>` (N more times than the log held when the keys were sent: the NEXT boot's line), or
# several such joined by ` && ` (all of them); a key token `click:N` presses the N-th control of the LAST
# `[login] accounts screen open ... panel_centers=((x, y), (x, y), (x, y))` line (printed after the window is registered) with the absolute pointer (usb-tablet:
# move to the centre, scaled as the kernel's `pal::set_abs` reads it against the `[display] gop WxH` panel, then a
# left press and release).
typist_start() { # <out log> <cap> <phase>...
    local out="$1" cap="$2"; shift 2
    python3 - "$TYPIST_DIR" "${TYPIST_PORT:?typist_start: TYPIST_PORT unset}" "${TYPIST_LOG:?typist_start: TYPIST_LOG unset}" "$cap" "$@" > "$out" 2>&1 <<'PY' &
import sys, time
sys.path.insert(0, sys.argv[1])
import qmp_type as q
port, log, cap = int(sys.argv[2]), sys.argv[3], float(sys.argv[4])
phases = [(a.split("|", 3) + [""])[:4] for a in sys.argv[5:]]  # ZENBOOKLANETYPED (Z16): an optional 4th field, the done marker
import re
def count_of(text):
    try:
        with open(log, "rb") as f:
            return f.read().count(text.encode("utf-8"))
    except OSError:
        return 0
def wait_all(spec, timeout, base=None):  # READSIDE5: `N*text`, `+N*text` (N more than at the keys) and ` && `
    items = []
    for it in spec.split(" && "):
        m = re.match(r"^(\+?)(\d+)\*(.*)$", it)
        if m and m.group(1):
            items.append(((base or {}).get(m.group(3), 0) + int(m.group(2)), m.group(3)))
        else:
            items.append((int(m.group(2)), m.group(3)) if m else (1, it))
    deadline = time.time() + timeout
    while time.time() < deadline:
        if all(count_of(t) >= n for n, t in items):
            return True
        time.sleep(0.25)
    return False
def click(n):  # READSIDE5: press the n-th painted control at its panel centre
    with open(log, "rb") as f:
        b = f.read().decode("utf-8", "replace")
    cs = re.findall(r"panel_centers=\(\((-?\d+), (-?\d+)\), \((-?\d+), (-?\d+)\), \((-?\d+), (-?\d+)\)\)", b)
    g = re.search(r"\[display\] gop (\d+)x(\d+)", b)
    if not cs or not g:
        raise SystemExit("[typist] click: no painted control centres or no panel size in the log")
    v = [int(x) for x in cs[-1]]
    x, y, w, h = v[2 * n], v[2 * n + 1], int(g.group(1)), int(g.group(2))
    if x < 0 or y < 0 or x >= w or y >= h:   # READSIDE5: no window when the line printed -> no click, the chain FAILS here
        raise SystemExit(f"[typist] click {n} REFUSED: control centre ({x},{y}) is not on the {w}x{h} panel (no window at the open line) — nothing clicked, the chain stops")
    ax, ay = min(q.ABS_MAX, ((2 * x + 1) * q.ABS_MAX + w) // (2 * w)), min(q.ABS_MAX, ((2 * y + 1) * q.ABS_MAX + h) // (2 * h))
    for ev in ([q.move_event("abs", "x", ax), q.move_event("abs", "y", ay)], [q.btn_event("left", True)], [q.btn_event("left", False)]):
        r = qmp.execute("input-send-event", {"events": ev})
        if "error" in r:
            raise SystemExit(f"[typist] click {n} refused: {r['error']}")
        time.sleep(0.15)
    print(f"[typist] click control {n} at panel ({x},{y}) of {w}x{h} (abs {ax},{ay})", flush=True)
qmp = q.Qmp(q.connect("127.0.0.1", port, 7200))
qmp._read_obj()
r = qmp.execute("qmp_capabilities")
if "error" in r:
    raise SystemExit(f"[typist] qmp_capabilities refused: {r['error']} — nothing typed")
t0 = time.time()
for n, (mark, label, spec, done) in enumerate(phases):
    lead = f"connected :{port}; " if n == 0 else ""
    print(f"[typist] {lead}waiting up to {cap:.0f}s for {mark!r}", flush=True)
    if not wait_all(mark, cap):
        raise SystemExit(f"[typist] {mark!r} not seen in {cap:.0f}s — nothing typed")
    print(f"[typist] form open at +{time.time() - t0:.1f}s; settling 4s", flush=True)
    time.sleep(4)
    keys = []
    for tok in spec.split():
        keys += [q.qcode(c) for c in tok[2:]] if tok.startswith("t:") else [tok]
    base = {m.group(2): count_of(m.group(2)) for m in (re.match(r"^\+(\d+)\*(.*)$", it) for it in done.split(" && ")) if m}
    for k in keys:
        if k.startswith("click:"):
            click(int(k[6:]))
            continue
        r = qmp.execute("send-key", {"keys": [{"type": "qcode", "data": k}]})
        if "error" in r:
            raise SystemExit(f"[typist] send-key {k!r} refused: {r['error']}")
        time.sleep(0.12)
    print(f"[typist] typed {label} ({len(keys)} keys) at +{time.time() - t0:.1f}s", flush=True)
    if done:   # ZENBOOKLANETYPED (Z16): a typed verb's phase holds on the line its command causes, up to the cap
        ok = wait_all(done, cap, base)
        print(f"[typist] {label}: {'saw' if ok else 'did NOT see'} {done!r} at +{time.time() - t0:.1f}s", flush=True)
        if not ok:
            raise SystemExit(f"[typist] {done!r} not seen in {cap:.0f}s after {label} — the chain stops here")
        continue
    ok = q.wait_for_marker(log, "[login] key taken by the screen", 10)
    print(f"[typist] the screen {'took' if ok else 'did NOT report taking'} a key", flush=True)
PY
    typist=$!
}
# READSIDE6 (SR10256 round 6, decision 6): THE test user's password — the fixture's one spelling (KEYBOOT4 / x86-login use the
# same literal); every typist phase that types it derives it from here. Typed as keys only: the transcripts print labels and
# key counts, never the text.
TYPIST_TEST_PW="correct-horse"
FIRSTUSER_PHASE="[login] installer: first-user form open|name + Tab + password + Tab + retype + Enter|t:una tab t:${TYPIST_TEST_PW} tab t:${TYPIST_TEST_PW} ret"
