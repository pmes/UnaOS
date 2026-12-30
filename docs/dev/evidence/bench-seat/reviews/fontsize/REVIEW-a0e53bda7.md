# Review of a0e53bda7 (exec-fontsize, round 12), against 0fcd6035b

By reading only, by SHA. Nothing built, no test run. Line numbers are at a0e53bda7. `chrome.rs`, `main.rs`, `net.rs`, `store.rs` are in
`unaos/crates/user-aether/src/`; `fetchseq.rs` is in `handlers/aether/src/net/`; `cookie.rs` and `encoding.rs` are in
`unaos/libs/net/http_core/src/`. Findings start at F61.

## Verdict

**Yes. a0e53bda7 may replace 0fcd6035b as the tip to merge and push.** By reading, the delta brings only small faults of its own (F66), and
F56 and F60 are cured.

This is not a yes to giving the browser to people. **F61 is HIGH**: while pictures load, the window is dead to all input, for up to about
15 minutes. It is older than this branch (the same loop stands at 48f9cd707, main.rs:1139-1161), and this round shortens it for some cases. Holding the
merge would not help anyone. Cure F61 and F62 before AETHER.ELF opens pages nobody chose.

| | Status |
|---|---|
| F56 Ctrl+S asks the network again | closed. chrome.rs:961-967, 1386; main.rs:523-528, 548 |
| F57 a silent host stops the browser | closed as reported (one host that does not connect: net.rs:253-270, 450-454). The freeze itself is open: F61 |
| F58 a press on the note reaches the page | closed. chrome.rs:384, 1343-1352. The press and its release are both spent |
| F59 two comments | closed. main.rs:510-513; net.rs:385-390, where an `https` address that sends to itself is now followed, up to 20 times |
| F60 pictures carry `Strict` cookies | closed. net.rs:299-305, 416-424, 439, 455-457. Left over: F63, F64, both narrow |

## The cookie rule on the road of a picture

| Question | Answer, by reading |
|---|---|
| "Same site" is computed from | the site of the page's own final address (`page.path`, net.rs:417-419) against that of the address asked (fetchseq.rs:295). Registrable domain; for an IP or a bare suffix, the host. **No scheme**: F63 |
| `Strict`, cross-site | withheld (cookie.rs:475) |
| `Lax`, cross-site | withheld: `top_level_navigation` is false (net.rs:303, cookie.rs:476) |
| No `SameSite` | treated as `Lax`, so withheld (cookie.rs:476) |
| `SameSite=None` | sent |
| `Secure` over `http` | not sent (cookie.rs:479), except to loopback names, which the rule treats as secure |
| Redirects | asked again at each hop, against the page's site. The chain is not remembered: F64 |
| `seq.site` | put back after a picture (net.rs:439, 455), so the next navigation counts from the page |
| `Set-Cookie`, cross-site picture | refused unless `SameSite=None` (cookie.rs:382), and `None` needs `Secure` (379). A top-level answer may set any kind, which is right |
| `Partitioned` | keyed by the page's site. On a volume page there is none: F66 |
| Volume page | has no site, so every network picture is cross-site. Right |

`site_of` made public: its body is unchanged. Its callers are `navigate` (fetchseq.rs:295) and `fetch_sub` (net.rs:419). The `site_of` in
`gneiss_pal::api::http` is another function. Nothing else is affected.

## Saving

- **Bytes:** after the content coding (gzip, br) is undone, before the charset is read (main.rs:523 stands before `from_utf8_lossy`, 531). An `http` page saves the `http` bytes.
- **Place:** always `<home>/Desktop`. The person does not choose.
- **Name:** the last piece of the address, percent-decoded, then `sanitize` (downloads.rs:62, 137-151): `/`, `\`, `:` and control characters become `_`, leading dots go, 200 bytes at most. The title is not used. I found no way out of the folder.
- **Collision:** a free name is looked for, ` (1)` and so on. An unclear probe refuses the save, so no file is written over.
- **Size:** the evidence file says 4 MiB at most. That holds for the coded bytes only: F62.
- **Not loaded:** the browser's error page is not saved; the line says "not saved, did not load".

## Findings

### F61. HIGH, older. While pictures load the window is dead to input, and nothing bounds the whole
main.rs:551, 576, 1198-1221; net.rs:93, 142-144, 253-270, 436; the only reader of input is main.rs:915.

- **Dead or not:** dead. The wait hook `tick` looks only at the clock. No event is read until all pictures and the icon are done. Esc, Ctrl+W,
  another tab, Back: none answers. The one way out is the window's close box: on x86 the kernel then kills the process (`wc_close_click`,
  `unaos/crates/kernel/src/arch/x86_64/syscall.rs`:6443-6487), and every tab is lost.
- **How long:** 30 pictures and an icon, 30 s each, about 15.5 minutes, plus name lookups, up to 2 s each on x86, which the deadline does not cut short.
- **It does not take 30 hosts.** The builder's figure counts silent hosts. Case: one page, 30 pictures at one host, which sends each picture complete after
  29 s. Every fetch succeeds, so `dead` stays empty: 14.5 minutes from one host. Likewise 30 ports of one host.
- There is no total bound per page.

Cure, small, before the thread of ELFPICTHREAD: a page's parts share one allowance, 20 s of waiting. `new_page` resets it; `fetch_by`, for a part, sets the
deadline to the smaller of `FETCH_MS` and what is left; with nothing left the picture fails at once, without a request, and stays "not loaded" until Reload. Then let
Esc end the loading: `tick` may read events, but must keep the ones it does not use.

### F62. MEDIUM, older. A small answer can unpack without limit and end the browser
encoding.rs:145-162; net.rs:94-95, 473.

- `BODY_MAX` is checked on the coded bytes (net.rs:191, 213). `decode` has no limit: `VecSink::push` grows until memory is out, and that allocation cannot be refused.
- Case: a picture of 4 MiB of gzip that unpacks to about 4 GiB. The browser runs out of memory and ends, with all its tabs. The codings may also be stacked.
  The time is not under the deadline either, so it adds to F61.
- New in this round: a page of the network now keeps a second copy of the unpacked bytes for as long as its tab lives. The copy itself is made safely (`try_reserve_exact`, main.rs:525).
- net.rs:94 ("and decoded") and `docs/dev/evidence/fontsize/sites.txt`, F56 ("4 MiB at most"), say more than the code does.

Cure: a sink that refuses past `BODY_MAX`, answered as `body-too-large`.

### F63. LOW-MEDIUM. "Same site" does not look at the scheme
net.rs:303, 419; fetchseq.rs:225-230, 296.

- Case: someone on the network answers for `http://bank.example/` with a page holding `<img src="https://bank.example/act?x=1">`. Both are `bank.example`, so the
  picture carries the `Strict` cookies, `Secure` ones too. The attacker cannot read them, but the request acts with them.
- The current cookie draft counts the scheme. Links have the same gap (fetchseq.rs:296).

Cure: for a part, also cross-site when the page's scheme and the asked address's scheme differ. For links, keep scheme and site together in `seq.site`.

### F64. LOW. A picture sent away and back counts as same-site again
net.rs:299-305; fetchseq.rs:295-297.

- Case: a page of `forum.example` shows a member's picture at `evil.example`, which redirects to `https://forum.example/logout`. The last hop carries the `Strict` cookies.
- A member who may name any picture address can write that address directly, so little is gained unless the forum filters addresses. As far as I know, common browsers do this too.

Cure, if wanted: a flag in `Sub`, set once a hop was cross-site and kept to the end.

### F65. LOW-MEDIUM, older, outside this delta. A link counts from the last page fetched, not from the page it stands on
fetchseq.rs:296, 306, 316; `unpark`, chrome.rs:735-753, does not touch `seq.site`.

- Case 1: tab 1 shows `evil.example`; tab 2 then loads `bank.example`. Back in tab 1, a click on a link to the bank counts as same-site and carries the `Strict` cookies.
- Case 2: a link on `evil.example` to `bank.example/a`, which redirects to `bank.example/b`. The second hop counts from the bank and carries them.

Cure: give `load` the page the link stands on, as `fetch_sub` has it, and hold that site for all hops.

### F66. LOW. Three small things
- **Partitioned cookie on a volume page.** net.rs:303 gives `partition: None`; cookie.rs:388 then stores a `Partitioned` cookie as an ordinary one, sent everywhere. Case: a
  saved page opened from the Desktop with a tracker's picture. Cure: refuse `Partitioned` when there is no partition.
- **One cut connection condemns a host.** net.rs:450-453: any `io` or `tls-transport` failure before a whole answer marks the host and port dead. Case: a server resets one picture of
  20; the other 19 are not asked for. Reload helps. Cure: mark dead only on name, connect, handshake and time.
- **The message for no memory.** If the copy of main.rs:525 is refused, Ctrl+S says "not saved, did not load" for a page that did load.

## Memory of `dead`

Bounded. One entry at most per fetch (net.rs:450-454), so 31 per page, however many hosts the page names, because only the first 30 pictures are asked for. `new_page` empties it (main.rs:1199).

## Panics, unsafe, files

- I found no new slicing, index or arithmetic that can panic. `now_ms() + SUB_CONNECT_MS` cannot overflow in practice; the note's box is plain `i32` sums of window sizes.
- No new `unsafe` block. The one changed line with `unsafe` (net.rs:136) only gains a field. `n.dead`, `n.jar`, `n.tls` and `n.seq` are lent as separate fields, and nothing calls `state` again meanwhile.
- Guarded files (`player.rs`, `keymap.rs`, una-abi, `xhci/mod.rs`, quartzite, bandy, `video/text.rs`): none appears in 48f9cd707..a0e53bda7.
- Nothing under `unaos/crates/kernel` or `unaos/libs` (so not font_core) changed in 0fcd6035b..a0e53bda7.

## Not read

TLS and certificate checking; the kernel's connect; `bg_kill` beyond its call, and whether it ends a program inside a system call at once; the close road on aarch64 beyond its
comments; the aarch64 name lookup's time; the inflater's and the Brotli decoder's insides (I saw no limit passed to them); how much memory the kernel gives a program before
it refuses; pixel_core's limits on picture sizes; `pdf::take` and `pdf::widen`; the host browser, so HOSTSAMESITE is taken from the queue row; the tests in full (I
read those for F57 to F60 and `stand.rs`). The tests' clock stands still, and no test holds a host that answers late.
