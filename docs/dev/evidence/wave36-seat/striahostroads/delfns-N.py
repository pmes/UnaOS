#!/usr/bin/env python3
# STRIAHOSTROADS N (SR1353): delete the host arms moved into timeline_core::face::says, their chain calls on Face::verb_unnamed's
# line, and their doc comments. Run once from the worktree root; prints each deletion's line range.
import re, subprocess, sys
p = 'handlers/stria/src/nle_face.rs'
CHAIN = "key_of_verb clip_list_word source_list_word selection_list_word track_list_word words_verb doc_info_word view_info_word key_for_verb sources_info_word playhead_info_word undo_info_word marks_info_word gaps_word used_step_word unused_word transitions_word used_word timeline_info_word clipboard_note_word selection_note_word clip_info_word track_info_word transition_list_word transition_info_word marker_list_verb marker_info_verb markers_verb".split()
FNS = CHAIN + "gaps_arg_word gaps_longest_word gap_longest_word words_noun key_actions words_syntax words_fit gaps_len gaps_at gaps_extreme source_clip_counts playhead_info_line playhead_info_time playhead_info_track".split()
src = open(p).read().split('\n')
line = src[295]
for f in CHAIN:
    pat = 'if let Some(r) = self.' + f + '(v) { return r; } '
    n = line.count(pat)
    if n != 1:
        sys.exit(f'chain {f}: {n}')
    line = line.replace(pat, '')
src[295] = line
sys.path.insert(0, '/root/unaos-bench/scratch/cloud/wave36/striahostroads/tools')
out = subprocess.run(['python3', '/root/unaos-bench/scratch/cloud/wave36/striahostroads/tools/fnbody.py', p] + FNS, capture_output=True, text=True).stdout
ranges = []
for m in re.finditer(r'^=== (\S+) (\d+)-(\d+)', out, re.M):
    name, a, b = m.group(1), int(m.group(2)), int(m.group(3))
    # skip a test-module fn of the same name (none expected)
    a0 = a
    while a0 - 2 >= 0 and src[a0 - 2].strip().startswith('///'):
        a0 -= 1
    ranges.append((a0, b, name))
names = sorted({r[2] for r in ranges})
missing = set(FNS) - set(names)
if missing:
    sys.exit(f'not found: {missing}')
dups = [n for n in names if sum(1 for r in ranges if r[2] == n) != 1]
if dups:
    sys.exit(f'two definitions: {dups}')
for a, b, name in sorted(ranges, reverse=True):
    print(f'delete {name} {a}-{b}')
    del src[a - 1:b]
open(p, 'w').write('\n'.join(src))
