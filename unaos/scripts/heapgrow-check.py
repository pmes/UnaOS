#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""GATE-HEAPGROW (LEDGER SR10725): the big aarch64 heap never rides a card.

UNAOS_HEAPGROW=1 (kernel feature `heapgrow`) lets the Pi heap pass 48 MiB. Until the bench boot of the heapprobe image has
been read (pi-queue HEAPMETAL), only `./arroyo kernel8-test` and `kernel8-run` may arm it.

Every file of the repo is read, but for prose (docs/, *.md), target/ and large binaries: scripts, env files, every Cargo.toml,
.cargo/config.toml, build.rs, the kernel's source. A line that names the knob is RED unless it is, whole, one of the lines
listed below at the place listed there. A shell comment after such a line is allowed only as ` # text` with no quote, `$` or
backtick in it, so nothing hides behind a `#` inside a string or a second command on the line. The kernel's own decision
(`let grows = …`, the calls of `pick` and the body of `pick`) is held to the letter.

What no reader of text can see is a name put together from parts. For that, `./arroyo kernel8` reads the finished card file
(`k8_card_check`) and deletes it if the feature's own string is in it; this gate holds that call in place.

usage: heapgrow-check.py [<repo root>]    exit 0 green, 1 red, 2 no verdict (a control failed).
"""
import os
import re
import sys

ROOT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
NAME = re.compile(r"heapgrow", re.I)
SKIP = {"target", ".git", "__pycache__", "node_modules", "gates-tmp"}
SELF = "unaos/scripts/heapgrow-check.py"
ARROYO = "unaos/arroyo"
KERNEL = "unaos/crates/kernel/src/"
IF = 'if [ -n "${UNAOS_HEAPGROW:-}" ]; then'
VERB = 'export UNAOS_HEAPGROW="${UNAOS_HEAPGROW-1}"'
# (place in arroyo, whole line without its indent) -> times it must be there. "" = the top level.
ARROYO_LINES = {
    ("", 'case "${UNAOS_HEAPGROW:-}" in'): 1,
    ("", '*) export UNAOS_HEAPGROW="" ;;'): 1,
    ("", IF): 1,
    ("", 'echo "✖ UNAOS_HEAPGROW is for kernel8-test and kernel8-run and never rides media (\'${1}\'): unset it"; exit 1 ;;'): 1,
    ("k8_card_check", 'grow="$(LC_ALL=C grep -a -o -F \'[heap] heapgrow image\' "$1" | wc -l | tr -d \' \')"'): 1,
    ("k8_card_check", 'echo "card check: ${1##*/} heapgrow=${grow} heapprobe=${probe} quarry=${quarry} control=${held} -> $([ "$grow" = 0 ] && [ "$held" != 0 ] && echo PASS || echo FAIL)"'): 1,
    ("kernel8", IF): 1,
    ("kernel8", 'K8_FEATS="${K8_FEATS},heapgrow"'): 1,
    ("kernel8", 'echo -e "${COLOR_YELLOW}  • UNAOS_HEAPGROW: the heap may pass 48 MiB (a QEMU test image; do not write it to a card)${COLOR_RESET}"'): 1,
    ("arm:kernel8-run|run-pi", VERB): 1,
    ("arm:kernel8-test|test-pi", VERB): 1,
    ("_gates_one", 'heapgrow) e=("$R") ;;'): 1,
    ("_gates_plant", "heapgrow)   printf 'export UNAOS_HEAPGROW=1  # GATEPATH plant\\n' >> \"$C/unaos/scripts/image-line-pi.env\"; echo 'image-line-pi.env' ;;"): 1,
}
# Lines that must stand in arroyo though they do not name the knob: the card file is read, and deleted when it is wrong.
ARROYO_HOLD = [
    ("kernel8", 'k8_card_check "$K8_IMG" || { rm -f "$K8_IMG"; exit 1; }'),
    ("k8_card_check", '[ "$grow" = 0 ] && [ "$held" != 0 ]'),
]
FILE_LINES = {
    "unaos/scripts/banner-cert.sh": {"heapgrow|[heap] heapgrow image|baremetal|measured"},
    "unaos/crates/kernel/Cargo.toml": {'heapgrow = ["baremetal"]'},
    KERNEL + "frames.rs": {
        '#[cfg(feature = "heapgrow")]',
        'serial_println!("[heap] heapgrow image: the window may pass 48 MiB (a QEMU test build, never a card)");',
        'let grows = cfg!(feature = "heapgrow") && !cfg!(feature = "heapprobe") && s.src == Source::Mailbox && dtb.1 == 0 && dtb.0 < HEAP_LO;',
    },
}
# The kernel's decision: every use of `grows` and every call that picks a window from the real board.
DECISION = {
    'let grows = cfg!(feature = "heapgrow") && !cfg!(feature = "heapprobe") && s.src == Source::Mailbox && dtb.1 == 0 && dtb.0 < HEAP_LO;',
    "let (start, size, why) = pick(&s.b, s.ram, !grows)?;",
    "pick(&s.b, s.ram, false).map_or((0, 0), |(a, l, _)| (a, a + l))",
    "pick(&b, ram, held).map(|(s, l, why)| (s / M, l / M, why))",  # `tests frames`, on banks of its own
    "fn pick(b: &Build, ram: u64, held: bool) -> Option<(u64, u64, &'static str)> {",
}
# The rule itself (H30): a held board gets 48 MiB and nothing else. Spaces and comment lines do not count.
PICK = """fn pick(b: &Build, ram: u64, held: bool) -> Option<(u64, u64, &'static str)> {
let sizes: &[u64] = if held { &[48] } else if ram >= 900 << 20 { &[256, 128, 64, 48] } else { &[128, 64, 48] };
for (i, &mib) in sizes.iter().enumerate() {
if let Some(s) = lowest(b, mib << 20) {
return Some((s, mib << 20, if held { "held" } else if i == 0 { "rule" } else { "gap" }));
}
}
None
}"""
TAIL = re.compile(r"\s+# [^\"'`$]*$")
red, seen, held, files = [], {}, set(), 0


def bad(rel, n, why, text):
    red.append(f"RED {rel}:{n} {why}: {text.strip()[:140]}")


def match(code, allowed):
    """The allowed line that `code` is, whole, with at most a plain shell comment after it."""
    if code in allowed:
        return code
    for a in allowed:
        if code.startswith(a) and TAIL.fullmatch(code[len(a):]):
            return a
    return None


def arroyo(text):
    where = ""
    for n, l in enumerate(text, 1):
        m = re.match(r"([A-Za-z_0-9]+)\(\) *\{", l)
        if m:
            where = m.group(1)
        elif l.startswith(("}", "esac", "fi")):
            where = ""
        m = re.match(r"    ([a-z0-9_|-]+)\)( |$)", l)
        if m and not where:
            where = "arm:" + m.group(1)
        elif where.startswith("arm:") and re.match(r"        ;;", l):
            where = ""
        code = l.strip()
        for h in ARROYO_HOLD:
            if (where, code) == h:
                held.add(h)
        if not NAME.search(l) or code.startswith("#"):
            continue
        # An arm of a `case` at the top level (the head of the file) is still the top level.
        for place in (where, "" if where.startswith("arm:") and n < 1000 else where):
            a = match(code, {c for (p, c) in ARROYO_LINES if p == place})
            if a:
                seen[(place, a)] = seen.get((place, a), 0) + 1
                break
        else:
            if re.fullmatch(r'"arm-pi +\S+ [a-z0-9_,-]+"', code):
                seen["check-leg"] = 1
            elif re.fullmatch(r'GATES_SET="[a-z0-9:/_. -]+"', code) and len(NAME.findall(code)) == 2 and "heapgrow:unaos/scripts/heapgrow-check.py" in code:
                seen["gates-set"] = 1
            else:
                bad(ARROYO, n, f"the knob outside its places (in {where or 'the top level'})", l)


for base, sub, names in os.walk(ROOT):
    rb = os.path.relpath(base, ROOT)
    sub[:] = [x for x in sub if x not in SKIP and not (rb == "." and x == "docs")]
    for name in names:
        path = os.path.join(base, name)
        rel = os.path.normpath(os.path.join(rb, name))
        if rel == SELF or name.endswith(".md") or os.path.islink(path) or not os.path.isfile(path) or os.path.getsize(path) > 8 << 20:
            continue
        with open(path, "rb") as f:
            raw = f.read()
        files += 1
        decision = rel == KERNEL + "frames.rs"
        if not NAME.search(raw.decode("latin-1")) and not decision and rel != ARROYO:
            continue
        text = raw.decode("utf-8", "replace").split("\n")
        if rel == ARROYO:
            arroyo(text)
            continue
        if decision:
            at = next((i for i, l in enumerate(text) if l.startswith("fn pick(")), None)
            if at is not None:
                end = next(i for i in range(at, len(text)) if text[i] == "}")
                body = "\n".join(c for c in (l.strip() for l in text[at:end + 1]) if c and not c.startswith("//"))
                if body == PICK:
                    seen["pick"] = 1
                else:
                    bad(rel, at + 1, "the rule `pick` is not the one this gate holds", text[at])
        for n, l in enumerate(text, 1):
            code = l.strip()
            if decision and not code.startswith("//") and re.search(r"\bgrows\b|\bpick\b", code):
                if code in DECISION:
                    seen[("decision", code)] = seen.get(("decision", code), 0) + 1
                else:
                    bad(rel, n, "the kernel's decision to grow is not the one this gate holds", l)
                    continue
            if not NAME.search(l):
                continue
            if (rel.endswith((".rs",)) and code.startswith("//")) or (rel.endswith((".toml", ".spec")) and code.startswith("#")):
                continue
            if code in FILE_LINES.get(rel, ()):
                seen[(rel, code)] = seen.get((rel, code), 0) + 1
                continue
            bad(rel, n, "a metal image recipe or env file names the knob" if rel.startswith("unaos/scripts/") else "a file with no business naming the knob", l)

# Controls: every listed line is where it is listed. If one is gone the reader is broken, or a guard is.
missing = [f"{p or 'top level'}: {c[:60]}" for (p, c), k in ARROYO_LINES.items() if seen.get((p, c), 0) != k]
missing += [f"{p}: {c[:60]}" for (p, c) in ARROYO_HOLD if (p, c) not in held]
missing += [f"{r}: {c[:60]}" for r, cs in FILE_LINES.items() for c in cs if not seen.get((r, c))]
missing += [f"decision: {c[:60]}" for c in DECISION if seen.get(("decision", c), 0) != 1]
if "pick" not in seen:
    missing.append("the rule `pick`")
text = open(os.path.join(ROOT, ARROYO), encoding="utf-8").read()
i = text.find("\n" + IF)
block = text[i:text.find("\nfi\n", i)] if i >= 0 else ""
if "|kernel8|baremetal|kernel8-install|install-pi|" not in block:
    missing.append("the refusal on the card verbs")
if files < 1000:
    missing.append("enough files")
for r in red:
    print(r)
for m in missing:
    print(f"NOT FOUND {m}")
print(f"GATE-HEAPGROW: files={files} places={sum(seen.values())} red={len(red)} missing={len(missing)} -> {'FAIL' if red else 'NO VERDICT' if missing else 'PASS'}")
sys.exit(1 if red else 2 if missing else 0)
