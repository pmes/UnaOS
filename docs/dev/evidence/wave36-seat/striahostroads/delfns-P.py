#!/usr/bin/env python3
# STRIAHOSTROADS P (SR1355): delete the host arms moved into timeline_core::face::picks, their chain calls on
# Face::verb_unnamed's line and their doc comments. Run once from the worktree root (after rename-hostroads.py forward).
import re, subprocess, sys
p = 'handlers/stria/src/nle_face.rs'
CHAIN = "source_select_word clip_pick_word deselect_track_word view_selection_word select_view_word find_step_word find_clip_word tc_verb goto_verb rows_scroll_word transition_pick_word select_at_markers_verb marker_pick_verb".split()
FNS = CHAIN + "source_select_pick source_select_noted view_selection_span goto_target tc_set tc_unit_of grade_slider_verb".split()
src = open(p).read().split('\n')
k = [i for i, l in enumerate(src) if 'if let Some(r) = self.open_recent_verb(v) { return r; }' in l]
if len(k) != 1:
    sys.exit('chain line')
for f in CHAIN:
    pat = 'if let Some(r) = self.' + f + '(v) { return r; } '
    if src[k[0]].count(pat) != 1:
        sys.exit(f'chain {f}: {src[k[0]].count(pat)}')
    src[k[0]] = src[k[0]].replace(pat, '')
open(p, 'w').write('\n'.join(src))
out = subprocess.run(['python3', '/root/unaos-bench/scratch/cloud/wave36/striahostroads/tools/fnbody.py', p] + FNS, capture_output=True, text=True).stdout
src = open(p).read().split('\n')
rs = [(int(a), int(b), n) for n, a, b in re.findall(r'^=== (\S+) (\d+)-(\d+)', out, re.M)]
if sorted(r[2] for r in rs) != sorted(FNS):
    sys.exit(f'found {sorted(r[2] for r in rs)} want {sorted(FNS)}')
for c in ['pub const GRADE_SLIDER_USAGE: &str', 'const GRADE_SLIDER_CH: [&str; 3]']:
    ks = [i for i, l in enumerate(src) if l.startswith(c)]
    if len(ks) != 1:
        sys.exit(f'const {c}: {len(ks)}')
    rs.append((ks[0] + 1, ks[0] + 1, c))
for a, b, n in sorted(rs, reverse=True):
    a0 = a
    while src[a0 - 2].strip().startswith('///'):
        a0 -= 1
    print(f'delete {n} {a0}-{b}')
    del src[a0 - 1:b]
open(p, 'w').write('\n'.join(src))
