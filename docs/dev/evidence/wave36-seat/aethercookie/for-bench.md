# For the bench, from the cookie and address work

1. **http_core has one new field**, `Request.at` (unaos/libs/net/http_core/src/host.rs, with host/upgrade.rs): the addresses to connect to.
   Empty is as before. It is behind the feature `host`: `cargo check -p http_core --no-default-features` leaves a dependency file without
   host.rs in it, and `unaos/crates/user-aether/Cargo.toml:51` takes http_core with no feature. AETHER.ELF's source set is unchanged.
   So is `handlers/aether/src/chrome/history.rs`, which it links.
2. **gneiss_pal's HTTP client takes a hook** (`api/hops.rs`). A client without one is as it was: vein, foreman, comscan.
3. **AETHER.ELF, by reading only.** It hands a navigation over with the cookies of a cross-site one: Strict stays at home, and it never sends a
   POST (user-aether/src/net.rs:252, handlers/aether/src/net/fetchseq.rs:296). So it does not have the hole of SR1896; it is stricter than
   Chromium for an address that is typed, which it treats alike. It runs no script and enforces no Content-Security-Policy (net.rs:43), so has
   none to key by an address.
4. **The shell**: vessels/aether-shell passes on who caused a navigation. A face of its own on the bench would need the same (`nav_initiator`,
   `entry_initiator`, `arriving`, and the `_from` functions), or every navigation is a person's. It restores no session from disk.
5. **A run of mine fetched from the internet, against my brief.** `cargo test -p http_core --features host,h2` asked raw.githubusercontent.com
   for 605 files, all by pinned commit (tests/vectors.txt): urltestdata.json and IdnaTestV2.json, 444 of abarth/http-state, 159 of
   http2jp/hpack-test-case. I had not read the helpers first. I told the seat at once, but of two files; my message with the right number was
   stopped by the session's permission check, so it stands here and in my report. The files went with the target directory.
6. **Tests that ask other machines**, found by reading, none run, none changed but the first:
   - unaos/libs/net/http_core/tests/common/mod.rs (URL vectors): only with `AETHER_TEST_FETCH=1` since SR1898
   - unaos/libs/net/http_core/tests/cookies_http_state.rs:28 and tests/h2_kats.rs:29: curl, raw.githubusercontent.com. Still do
   - unaos/libs/text/font_core/tests/common/mod.rs:132: curl, raw.githubusercontent.com (Noto, UCD; by branch, not by commit)
   - unaos/libs/web/html_core/tests/common/mod.rs:48: curl, raw.githubusercontent.com
   - unaos/libs/web/css_core/tests/common/mod.rs:46: curl, raw.githubusercontent.com (`CSS_OFFLINE` stops it)
   - unaos/libs/web/js_core/tests/test262.rs:33: git fetch, github.com/tc39/test262 (`JS_OFFLINE` stops it)
   - unaos/libs/media/vp9_core/tests/common/mod.rs:38 and vp8_core/tests/common/mod.rs:38: curl, storage.googleapis.com
   - unaos/libs/media/av1_core/tests/common/mod.rs:92: curl, storage.googleapis.com and raw.githubusercontent.com
   - unaos/libs/media/h264_core/tests/common/mod.rs:56: curl, www.itu.int
   - unaos/libs/media/audio_core/tests/common/mod.rs:52: curl, raw.githubusercontent.com
   - unaos/libs/sys/tls_core/tests/m9_ct.rs:59: curl, raw.githubusercontent.com (its vectors.txt names curl.se too; `TLSCORE_OFFLINE`)
   - unaos/libs/sys/crypto_core/kat/mod.rs:135: curl, raw.githubusercontent.com (`CRYPTO_OFFLINE`)
   - unaos/libs/ml/infer_core/tests/common/mod.rs:50: curl, registry.npmjs.org, amazonaws.com, raw.githubusercontent.com
   - tools/play-check/tests/audio_oracle.rs:55: curl, the addresses of audio_core's list
   aether's own three were cured by SR1885. git_core's and vaire's start git, on directories of this computer.
7. **A red seen once**: `wpt_urltestdata` 888 of 896, in that same run; eight hosts of punycode (`xn--pokxncvks`, `xn--`) that html_core::url
   refuses and the vectors accept. Vectors: web-platform-tests 564b9b1eb1387ef42456f1cba77d2d38599fad61. Not run at the base. No commit of mine
   touches html_core.
