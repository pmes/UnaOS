# aetherwin: for the bench

Shas on exec-rmbp-aetherimg: b363cf9f5 (SR1949, SR1950) · e01e4e38d (SR2044) · 4d43c31bc (SR2015) · c2f7d57a1 (merge of exec-rmbp-wallrev
fc3ee9868) · 7b06d945a (SR2049).

To try on glass, GTK and macOS (the messages were read in quartzite, seen on no face):
1. A page with `<a target=_blank>`: click (tab in front), middle click and Ctrl+click (behind; Command on macOS), with Shift (in front).
   BrowserButton's press must come before BrowserClick, or Ctrl is not seen.
2. Close the tab: back to the page it came from. A tab opened by a page in a tab group stays in the group.
3. A page that calls window.open by a timer with no click: the status line says it once, for eight seconds; a link's address goes first.
4. A tab opened behind plays, focuses and copies nothing.

Script on AETHER.ELF: none. It links no js_core, no resvg, no usvg (read at 7b06d945a), so SR2044 and SR2015 do not reach it. It resolves a
`file:` address in a page of the web for a picture and a link (user-aether main.rs resolve): yours, exec-aetherfile.

js_core/tests/test262.rs:33 runs `git fetch` from github.com unless JS_OFFLINE is set, and passes without judging when it is.
conform_rows: c_what_is_given_away_is_gone and b_an_iframe_shows_no_more_of_its_content are races under load; alone they pass.
Tests that need fonts: four pages of engine_tests moved from https to file: with SR2044.
Chromium measurements: loopback namespace, evidence/wave36-seat/aetherpage/sealed.sh; w1 to w7 in evidence/wave36-seat/aetherwin.
