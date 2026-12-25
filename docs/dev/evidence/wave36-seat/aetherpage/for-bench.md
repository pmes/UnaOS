# For the bench, from the page work

1. **No test of http_core asks another machine unless a person sets `AETHER_TEST_FETCH=1` (SR1899).** The list in aethercookie/for-bench.md
   (item 6) missed two tests, because they use http_core's own client and not curl. Both are in unaos/libs/net/http_core/tests/host_e2e.rs:
   - `online_api_anthropic_com`: up to two POSTs to https://api.anthropic.com/v1/messages without a key, whenever DNS answered
   - `online_connect_proxy`: a GET of raw.githubusercontent.com through `HTTPS_PROXY`, whenever that variable was set
2. **The earlier run probably sent those too** (aethercookie/for-bench.md item 5, `--features host,h2`): it reached url_wpt, which cargo runs
   after host_e2e. So the 605 files are probably not all it asked for. Inferred from order, no log.
3. **How it was shown**: fetch-proof.txt (counts) and fetch-proof.trace.txt (the calls). The whole suite, once, where only loopback exists:
   0 attempts at anything but loopback, 19 connections to loopback, 179 child processes, none of them curl. Four tests skip whole without their
   files and two without the switch; they count as passed, so of 50 passed 44 were measured.
4. The other crates of that list are unchanged and still fetch by themselves.
5. **The shell**: main.rs has two changed lines (SR1948): the status line asks `engine.notice()` last, and the page's information adds
   `engine.refused_here()`. A face of its own on the bench needs both, and must call `set_shown(false)` for a page nobody sees, as the shell
   does every frame: without it a page counts as in front and runs at full speed (SR1947).
6. **To look at by hand**, as no face was run here: the notice in the status line (GTK image_view.rs:291, macOS status_line.rs:30) at its
   length, and in the page-info popover (GTK url_bar.rs:188).
7. **Chromium was measured where only loopback exists** (sealed.sh): its own requests to its maker could not leave either. The earlier
   measuring scripts did not do that.
8. **The page's clock in tests** stands still after `event_loop::settle`; use `advance_clock`, not `sleep`, for a page's time.
9. **Seen on the way, not changed**: in a frame of the page's own origin a script does not find an element by its bare id
   (AETHER-FRAME-NAMED-ACCESS); a press on a button puts the caret in the text beside it (AETHER-BUTTON-CARET); I found no road by which
   an engine asks the shell for a new tab: `window.open` makes a window inside the engine (js/frames_open.rs) that no face shows. By
   reading only.
