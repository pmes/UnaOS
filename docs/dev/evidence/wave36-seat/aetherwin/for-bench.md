# aetherwin: for the bench

Shas on exec-rmbp-aetherimg after 7b06d945a, oldest first: 808565c7d (a test, reports) · e749c3fa7 SR2016 · af2221114 and 3cddb5408 SR2017 ·
0005858a2 SR2018 (Stria) · a586897ef SR2019 · 1dbf37e98 · 8acb3d516 SR2046 · ca48ac451 · 9fe764a86 SR2020 · 85f3c57ac (merge of
exec-rmbp-wallrev 0f857fd4a) · 6e0d13c24 SR2052 · 99cca861b SR2022.

For the merge of exec-aetherfile (AETHER-ELF-REACH-MERGE):
1. `Initiator::leads` asks the URL parser now and reads no scheme from text. net/mod.rs, the first lines of `fetch_document_from`, still does.
2. reach.rs is as it was: `Road` and `may_name` untouched. tests/file_reach.rs `the_rule_reads_a_scheme_as_the_standard_does` is ignored and
   goes green with your reader.
3. The player does not depend on it: media/mod.rs `for_player` allows http, https, and file for a file page, by the parsed scheme.
AETHER.ELF is reached by none of these: no script, no canvas, no player.

To try on glass:
1. A page with a film and sound, a local .html file with a film beside it, a film opened from Matrix. All go by `file://` as before.
2. A page that fails to load, by typing, by a link and by reload: the red page with the address as text.
3. A local .html file with a form: it is sent as before.
4. New tabs, as in the first list: a link that asks for one, the middle button, Ctrl or Command, with Shift; closing it.

Chromium measured on loopback alone: w1 to w13 in evidence/wave36-seat/aetherwin.
js_core/tests/test262.rs:33 runs `git fetch` unless JS_OFFLINE is set (yours). tools/aethervideo-check/tests/oracle.rs runs Chromium outside
the sealed namespace and is late on a busy machine: one red here, by Chromium's picture, green alone.
