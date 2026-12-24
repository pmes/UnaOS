# For the bench, from the frame-selection work

1. **Tests no longer fetch anything by themselves (SR1885).** Three test files of aether used to fetch by a program of their own, which no
   check inside the process can see:
   - `handlers/aether/tests/style_time.rs`: `curl`, two files from raw.githubusercontent.com (`tests/vectors.txt`);
   - `handlers/aether/tests/wpt_dom.rs`: `git fetch` of the web-platform-tests from github.com, when `target/wpt` is not there;
   - `handlers/aether/tests/wpt_apis.rs`: the same.
   They do it now only with `AETHER_TEST_FETCH=1`. Without it, and without the files, those cases are SKIPPED and the run is green, as it was
   on a machine that is offline: read the skip lines. If a run on the bench relied on the first fetch, set `AETHER_TEST_FETCH=1` once, or
   point `AETHER_WPT_DIR` (and `AETHER_VECTORS_DIR`) at what is there already.
2. **A test binary of aether can end red with every test "ok".** The last lines then say `LOOPBACK-GUARD:` and the addresses. A test asked
   another machine for something, often on a thread no test waits for.
3. **What the shell sends.** `vessels/aether-shell` calls `set_shown`, `take_copied` and `clipboard_written` at the head of `Tab::frame`. It is the one shell that embeds
   the engine. A face of its own on the bench would need the same line, or copying from a frame of another site and a page's own "copy" buttons do nothing.
4. **The clipboard leak (SR1887)** was in the host engine from 5bf8da250 (2026-10-13) to c41b84a7a. `unaos/crates/user-aether` and `unaos/libs` have no `__clipboard`:
   AETHER.ELF never had it.
