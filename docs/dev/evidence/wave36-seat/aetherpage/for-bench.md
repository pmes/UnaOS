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
