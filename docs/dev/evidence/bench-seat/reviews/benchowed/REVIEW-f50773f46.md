# Review of exec-benchowed, 22fa1d18f..f50773f46

All of this is by reading, by sha, in UnaOS-rmbp. Nothing was built or run.

**Verdict: PASS WITH CONDITIONS.** Conditions: B1, B2, B3. The rest can be ledger rows.

Guarded files: `git diff --name-only 22fa1d18f f50773f46` lists 37 files. None is player.rs, keymap.rs, una-abi, xhci/mod.rs,
quartzite, bandy, video/text.rs or anything under audio_core.

## A. Test fetches (SR10575)

**B1. HIGH. A test still goes to the internet with no knob.** unaos/libs/sys/vein_ring3/tests/veintls.rs:259 `public_api_anthropic_com`
(DNS at :265, connect at :270, request at :280). vein_ring3 is a member of the root workspace (Cargo.toml:44).
Scenario: a plain `cargo test -p vein_ring3` on a machine with a network looks up api.anthropic.com and sends it a Messages request with no
key. When it cannot connect, it prints a captured line and returns, so it counts as passed and is not named as NOT RUN.
The file is not in this delta. The claim "no test fetches now unless a person sets it" (LEDGER SR10575, test_fetch.rs:4) is therefore false.
Cure: `may_fetch` as the first line of that test.

**B2. MEDIUM. The web-platform-tests checkout can be widened over the network before the knob is asked.**
handlers/aether/tests/wpt_apis.rs:93-97 (the knob is at :101) and wpt_dom.rs:127-131 (the knob is at :135). The checkout was made with
`--filter=blob:none` (wpt_apis.rs:106, wpt_dom.rs:140), so `git checkout` / `read-tree -mu` with a wider sparse set makes git fetch the
missing blobs. Scenario: a person runs wpt_dom once with the knob. Its SPARSE (wpt_dom.rs:68) has no css/css-typed-om, web-animations or
other directories of API_DIRS (wpt_apis.rs:40). Later, with no knob, `cargo test --release -p aether --test wpt_apis` finds the checkout
incomplete, widens it, and git asks github.com. A debug build returns earlier unless AETHER_WPT or AETHER_WPT_ONLY is set.
The widening is older than this delta. Cure: ask `allowed()` before the widening. (That git fetches lazily here is from its documented
partial-clone behaviour; I did not run it.)

**B4. LOW-MEDIUM. Skips that never reach the NOT RUN list.** How it works: `skipped()` writes to the real stderr and notes the thread's
name; a `.fini_array` / `__mod_term_func` entry prints the list when the binary ends. libtest still says `ok`, and the exit code is 0.
These go round it, with captured prints and a return:
- http_core/tests/cookies_http_state.rs:34 and :49, h2_kats.rs:32 and :48: with the knob on, a failed fetch or a wrong aggregate sha256.
  Scenario: the cached http-state suite is damaged; the test asserts nothing, says `ok`, and nothing is named.
- http_core/tests/host_e2e.rs:293, :338, :354; tls_core m4_oracle.rs:325, m8_negative.rs:134-159: with the knob on but no DNS, proxy or roots.
- Missing tools, never in the list: tls_core m4_oracle.rs:48, m9_ct.rs:305 and :340, m11_hybrid.rs:157, tests/support/mod.rs:43;
  http_core aia_e2e.rs:33, h2_e2e.rs:36, host_e2e.rs:33; vein_ring3 veintls.rs:52.
So an empty NOT RUN list does not mean that everything ran.

**B5. LOW. The NOT RUN text can mislead.**
- wpt_dom.rs:107 and wpt_apis.rs:74 always give "fetched only with UNAOS_TEST_FETCH=1" as the reason, also when the knob is set and git
  failed, or when AETHER_WPT_OFFLINE is set.
- The number is of thread names. A skip in a spawned thread is counted under "a thread without a name" (test_fetch.rs:38), all as one.
- tools/crypto-check takes kat/mod.rs, so it prints "test(s) that the count above calls passed", though it is no test and already says SKIPPED.
- Anything that reads only the exit code or the `test result:` line sees green. unaos/arroyo has no reader of NOT RUN.

Looked at and found sound: the knob is read from the environment at each call; no test sets either name; the crates' OFFLINE knobs come
first; av1_core asks it inside the fetch closure, before curl. No build.rs has curl, reqwest, TcpStream or an address to fetch.
audio_core/tests/common/mod.rs:52 still fetches with no knob; the ledger says so. unaos/builder/src/main.rs:317 runs curl too: a build
tool, not a test.

## B. Sealed verdict (SR10576, SR10579)

No way found to write a `Pass` by hand outside helm::machine. Its fields are private; it has no constructor, no Default, no serde.
Clone and Copy give only the same pass, for the same program and machine, and `start` (pump.rs:76) checks both. `helm_pass` is under
`#[cfg(test)]` in pump.rs:1864 and otherwise only in tests/.

**B6. MEDIUM, named as open in the ledger. A pass can still be had from a hand-made review.** make_core/src/review.rs:28 has open fields.
Scenario: `Review { refusals: vec![], asks: vec![FirstRun { digest }], machine, .. }` with an `Approved` whose list is open too
(machine.rs:138), or with a Policy of all `Pass`, gives a real `Verdict::Pass` for a program make_core refuses. So "a verdict may only be
made by the gate" holds, and "a pass means make_core looked at it" does not. It waits for `make_core::Checked`.

**B7. LOW. An inch machine's jog bound is read as mm.** handlers/comscan/tests/tcp.rs:1509 now makes the machine inches, the only way
make_core passes an inch program. pump.rs:1493 `axis_travel` and :1500 `bound` never look at `Machine::units`. Scenario: a machine
declared in inches with 14 in of X has its jog bounded at 14 mm, and `envelope_words` says a difference that is none. The error is to the
tight side. The test does not see it: its jog has no position report. Product code is unchanged here.

The 34 sites (tcp 13, tty 14, ws 3, console 2, pump.rs 2) keep what they judge, except the named fixtures: the inch machine, three Marlin
envelopes narrowed to the X travel, and the console mill with one axis. The two console tests no longer start from the vessel's own machine.

**SR10579 is not a regression.** No product code calls `gate` or `arm`; only tests do. The refusal comes from make_core/src/machine.rs:194,
which this delta does not touch. It will stop the first real wiring: vessels/una/src/main.rs:231 starts from `undeclared_machine`. Feeds
alone will not cure it for every program: a declared machine has no tools either, so a tool change is refused as UnknownTool.

## C. Trash index (SR10577, SR10578)

**B3. MEDIUM. Matrix still takes the first line of a name; trash_core now takes the last.** handlers/matrix/src/bin.rs:251-252 (the
listing; its comment "the first is what trash_core puts back by" is now false) and :374 (`Lot::back`, `v.front()`).
Scenario: an older index holds `/home/una/a.txt  a.txt  1` and `/home/una/new/a.txt  a.txt  4`, and the new file is in the Trash. The
window shows /home/una as its origin. Put back alone, it goes to /home/una/new. Put back with `put_all`, it goes to /home/una: the wrong
folder, the very fault SR10578 cures. The other line stays in the index. Before this delta both sides took the first and agreed.
It needs an index with two lines of one name whose file is there. Matrix clears dead lines before each trash (bin.rs:188), so this is rare.
Cure: the last line in both places, and drop all lines of that name.

**B8. LOW. `trash` now rewrites the whole index when it drops a stale line** (trash_core/src/lib.rs:343-345). Before, it only appended.
- Lines that do not parse are lost. Scenario: older code made a person's `.index` the Trash's index; their words are still in it. The next
  `trash` that meets a stale name writes the file again without them.
- If the store's `write_file` is not atomic, power lost in it loses every origin. Matrix's is written beside and renamed (bin.rs:470).
  The kernel's is `put_file` (kernel/src/fs/trash.rs:136), which I did not read.

**B9. LOW. In Matrix's file window a file called `.index` is still refused** (usage_core/src/trash.rs:206), so SR10577 is not reached there.
No loss; the refusal is now needless.

The cases asked, in trash_core itself:
- Empty or absent index: nothing to drop, no rewrite; `restore` says not-in-trash.
- One entry: as before.
- Duplicate names: the last line is used and all of that name go. Only one thing of a name can be in the Trash, so this is right.
- Written by older code: right for stale lines. A line naming `.index` itself still restores: the whole index file goes to the person's
  path, with the Trash's lines at its end, and the other entries are written anew.
- `empty` does not use the entries and was not changed; it cannot pick a wrong one.

## Not read
The bodies of most tests in the 34 sites; the aether loopback guard and aether's in-crate tests; stria's and gneiss_pal's tests beyond a
search for fetches; Python, Node and shell helpers beyond a search for fetch calls; the kernel's `put_file` and FAT rename; quarry's Trash
callers; the size ceiling for trash_core; commits after f50773f46. The search for network use was by pattern, so a road written in some
other way could be missed.
