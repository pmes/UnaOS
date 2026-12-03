#!/usr/bin/env python3
"""LEDGERABSENCE: apply the nine measured substring replacements to a LEDGER.md (argv[1]).
Each old string must occur exactly once, inside the row whose id it names; the row keeps 7 cells."""
import re, sys

E = [
 ("SR33", "there is no bus verb to ask for a secret, no per-user keyring",
  "there was no bus verb to ask for a secret at this row's cut 58b3b3d05 (the verbs exist now, built on the HOLOCRON1 branch from 6eda77e37: holocron_core VERB_SECRET_GET = 144 at unaos/libs/sys/holocron_core/src/wire.rs:36, una-abi BUS_VERB_HOLOCRON_FIRST..BUS_VERB_HOLOCRON_LAST 144..151 at unaos/crates/una-abi/src/lib.rs:1732-1733; found by `git grep -n -e 'VERB_SECRET_GET: u8 = 144' -- unaos/libs/sys/holocron_core/src/wire.rs`, 1 hit at f5548c11c), no per-user keyring"),
 ("SR111", "a console with no Run verb, no repository state",
  "a console with no Run verb before this arc (built by its commit 327a9af33; at f5548c11c `git grep -n -e 'fn run(&mut self)' -- unaos/crates/user-una/src/main.rs` finds it at main.rs:429, Ctrl+R, 1 hit), no repository state"),
 ("SR124", "were bound to no key and no bandy verb;",
  "were bound to no key and no bandy verb before this arc (built by its commit c9895948a; at f5548c11c `git grep -n -e 'BrowserA11y(A11yVerb)' -- libs/bandy/src/signals.rs` finds the verb at signals.rs:298, 1 hit);"),
 ("SR403", "SAVERECENTOPEN — Aether had no open verb:",
  "SAVERECENTOPEN — Aether had no open verb before this arc (built by this row's commit 88eeb65f3; at f5548c11c `git grep -n -e 'pub fn open_key' -e 'pub fn open_panel' -- handlers/aether/src/chrome/host.rs` finds it at host.rs:1075 and :1090, 2 hits):"),
 ("SR573", "without a start (no bus verb, no dialect line)",
  "without a start (no bus verb, no dialect line, before this arc; built by this row's commit 20ebe80f8: at f5548c11c `git grep -n -e 'PumpHome {' -e 'PumpJog {' -- libs/bandy/src/signals.rs` finds PumpHome at signals.rs:1241 and PumpJog at :1244, 3 hits with the is_request arm :1279)"),
 ("SR613", "and no console verb table exists;",
  "and no console verb table exists (population=`git grep -c -e VERBS -e 'const TABLE' -e 'verb table' -- handlers/comscan`, hits=0 (at f5548c11c); control `git grep -c -e VERBS -- handlers/stria/src` 175; SR624 later gave the Console one typed `machine declare` line, `PumpCard::declare` at handlers/comscan/src/lib.rs:330, not a verb table);"),
 ("SR9856", "(the Player has no export verb)",
  "(the Player has no export verb: population=`git grep -n -F '\"export\"' -- unaos/crates/kernel/src/video/vplay.rs`, hits=0 (at f5548c11c), its key table EDIT_KEYS at vplay.rs:1993-2042 walked by reading (75 rows) with key_route at unaos/crates/kernel/src/video/player.rs:684-701 (Space, Left, Right); control `git grep -c -F '\"split\"' -- unaos/crates/kernel/src/video/vplay.rs` 1; the scope is this tree at f5548c11c: the bench's SR10254, not in this tree, removes EDIT_KEYS from vplay.rs, so this command and these anchors are dated to that sha)"),
 ("SR37", "91 claims cited in docs/dev/evidence/host-1004/DOCSYNC.md with 11 ledger/doc contradictions listed, unresolved)",
  "91 claims cited in docs/dev/evidence/host-1004/DOCSYNC.md with 11 ledger/doc contradictions listed, unresolved; evidence file docs/dev/evidence/host-1004/DOCSYNC.md was never committed to any ref in this clone: `git log --all --oneline -- docs/dev/evidence/host-1004/DOCSYNC.md` 0 lines and no deletion under host-1004 at f5548c11c, and the branch tip 15ccbcc1 is not an object here)"),
 ("SR133", "(docs/dev/evidence/aethermedia/AETHERMEDIA.md)",
  "(docs/dev/evidence/aethermedia/ELEMENTS.md :12, the `<video>` VP9 / H.264 / HEVC row; the row first cited AETHERMEDIA.md in that folder, a file no ref in this clone holds: `git log --all --oneline -- '*/aethermedia/AETHERMEDIA.md'` 0 lines at f5548c11c, the same glob on ELEMENTS.md 3)"),
]

path = sys.argv[1]
lines = open(path, encoding="utf-8").read().split("\n")
for rid, old, new in E:
    assert "|" not in new, rid
    hits = [i for i, l in enumerate(lines) if old in l]
    assert len(hits) == 1, (rid, len(hits))
    i = hits[0]
    assert lines[i].startswith(f"| {rid} |"), (rid, lines[i][:20])
    assert lines[i].count(old) == 1, rid
    before = lines[i].count("|")
    lines[i] = lines[i].replace(old, new)
    assert lines[i].count("|") == before, rid
    print(f"{rid}: line {i+1} replaced")
open(path, "w", encoding="utf-8").write("\n".join(lines))
