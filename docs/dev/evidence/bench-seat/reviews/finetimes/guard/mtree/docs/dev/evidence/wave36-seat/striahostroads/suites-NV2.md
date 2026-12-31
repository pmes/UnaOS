# NOSEL-VERBS-ALL NV2 (SR1390): whole test binaries before the commit (R143, the seat's per-commit rule)

| command | rc | counts |
|---|---|---|
| `cargo test -p timeline_core --no-fail-fast` (every binary) | 0 | 1795 passed, 0 failed, 15 binaries (NV1's 1794 + nosel_verbs_all_nv2_refusals_say_what_to_select) |
| `cargo test -p stria --no-fail-fast` (every binary) | 101 | 1807 passed, 1 failed: `striaentryusage_bare_word_refused_with_usage` (the known font red); 55 warning lines, as at NV1 |
| `cargo check -p timeline_core --no-default-features` | 0 | no_std + alloc, 10 warnings (unchanged) |

Before the pins were edited the same binaries were red on exactly the nine lines of changed-NV2.md (runs NV2-core-red /
NV2-stria-red, then NV2-stria2 after the host's refusal_note change), the font red aside.
