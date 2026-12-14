#!/usr/bin/env python3
# STRIAHOSTROADS E (SR1354): the host's edit arms that moved into timeline_core (editor.rs's tail block, face::edits) are
# deleted; their callers read the core. Run once from the worktree root; every replacement is count-checked.
import re, subprocess, sys
p = 'handlers/stria/src/nle_face.rs'
s = open(p).read()
def R(a, b, n=1):
    global s
    c = s.count(a)
    if c != n:
        sys.exit(f'{c} x {a[:90]!r}')
    s = s.replace(a, b)
L = s.split('\n')
# the chain entries on verb_unnamed's lines
line = L[292]
if not line.strip().startswith('if let Some(r) = self.title_ink_edit_word(v) { return r; }'):
    sys.exit('line 293 moved')
L[292] = None
for f in ['retitle_edit_word', 'mark_verb']:
    pat = 'if let Some(r) = self.' + f + '(v) { return r; } '
    if L[295].count(pat) != 1:
        sys.exit(f'chain {f}')
    L[295] = L[295].replace(pat, '')
s = '\n'.join(l for l in L if l is not None)
R('''            "rspeed" => rspeed_cycle(&mut self.state), v if speed_word(v).is_some() => speed_verb(&mut self.state, v),''', '''            ''', 1)
# the rest of that line (its comment) stays; the title arm goes whole
L = s.split('\n')
k = [i for i, l in enumerate(L) if l.lstrip().startswith('v if title_text(v).is_some() => add_title(')]
if len(k) != 1:
    sys.exit('title arm')
del L[k[0]]
s = '\n'.join(L)
R('''        let v = swap_sync_button_alias(v); // STRIACLIPSWAPSYNCBUTTON (SR9968): the button words read as `swap-prev sync` / `swap-next sync`, before the undo entry is named (file tail)''',
  '''        let v = timeline_core::editor::spelled(v); // STRIACLIPSWAPSYNCBUTTON (SR9968) / STRIAHOSTROADS E (SR1354): a button word's spelling is its form (`editor::SPELLINGS`), before the undo entry is named''')
R('''        if v == "close-all" {
            return self.gaps_all_note_verb("close-gaps all");
        }
''', '')
R('''        if v == "close-sync" {
            return self.gaps_more_note_verb("close-gaps sync");
        }
''', '')
R('''        let v = duration_ripple_alias(v); // STRIACLIPDURSTEPRIPPLEBUTTONS (SR9897): the button words read as `duration- ripple` / `duration+ ripple` (file tail)
''', '')
open(p, 'w').write(s)
FNS = 'speed_word speed_verb rspeed_cycle next_speed add_title mark_verb mark_arg source_in_out title_ink_edit_word retitle_edit_word swap_sync_button_alias duration_ripple_alias'.split()
out = subprocess.run(['python3', '/root/unaos-bench/scratch/cloud/wave36/striahostroads/tools/fnbody.py', p] + FNS, capture_output=True, text=True).stdout
src = open(p).read().split('\n')
rs = [(int(a), int(b), n) for n, a, b in re.findall(r'^=== (\S+) (\d+)-(\d+)', out, re.M)]
if sorted(r[2] for r in rs) != sorted(FNS):
    sys.exit(f'found {sorted(r[2] for r in rs)}')
CONSTS = ['pub const SPEED_CYCLE: [u32; 3]', 'pub const TITLE_SECS: u64 = 5;', 'pub const TITLE_INK_EDIT_REFUSAL: &str', 'pub const TITLE_SIZE_EDIT_REFUSAL: &str', 'pub const RETITLE_EDIT_REFUSAL: &str']
for c in CONSTS:
    k = [i for i, l in enumerate(src) if l.startswith(c)]
    if len(k) != 1:
        sys.exit(f'const {c}: {len(k)}')
    rs.append((k[0] + 1, k[0] + 1, c))
for a, b, n in sorted(rs, reverse=True):
    a0 = a
    while src[a0 - 2].strip().startswith('///'):
        a0 -= 1
    print(f'delete {n} {a0}-{b}')
    del src[a0 - 1:b]
open(p, 'w').write('\n'.join(src))
