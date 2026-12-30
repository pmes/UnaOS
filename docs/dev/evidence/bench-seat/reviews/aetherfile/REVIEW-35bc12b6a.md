# REVIEW 35bc12b6a (exec-aetherfile, SR10590, AETHER-ELF-FILE-REACH), delta 48f9cd707..35bc12b6a

Verdict: **PASS WITH CONDITIONS**. By reading only: nothing was built or run.
No way was found, by reading, for a web page to reach a `file:` address in AETHER.ELF. The conditions are A1 and A2.

Paths: `ua/` = unaos/crates/user-aether/src/, `ha/` = handlers/aether/src/. Lines are at 35bc12b6a.

## Findings

**A1. A `file:` address on the command line does not open on a first launch, though the ledger says it does. MEDIUM (a false statement, and a part of the rule not met; not a regression).**
`ua/net.rs:98` `arg_url` keeps argv[1] only when `is_net`, so everything else is dropped with no line.
- Input: with Aether not running, `aether file:///home/u/x.html`. Result: the welcome page, silently. The same command with Aether running can arrive as OPEN_ARG, and then opens the file.
- Quarry's program opener hands its file over as argv[1] too (kernel video/quarry/openers.rs `launch_with`), so a file it gives to a closed Aether is dropped the same way. Whether an .html file is mapped to Aether there was not read.
- The LEDGER row SR10590 ("gives on the command line ... still opens") and `ha/net/pageaddr.rs:21` (`By::Person`, "on the command line ... It may be a file") say otherwise.
- The old code did the same. Condition: let `arg_url` pass a file address or path, or correct both texts and queue the job.

**A2. No test covers the call sites. MEDIUM.**
The tests drive `resolve(.., By::Page)` and `navigate`. Who passes `By::Page` or `By::Person` is untested.
- Changing `By::Page` to `By::Person` at `ua/main.rs:542` (icon), `:905` (link by Enter), `:984` (link by click) or `:1149` (picture and image input) reopens that road, and every test in the delta stays green.
- The kernel's `tests aether` drive has no page of the web (it SKIPs by name: no server), so it does not cover this either.
- Condition: a test or source gate that pins the `By` of each caller, or a written "no test" for these four in the ledger row.

**A3. A refused icon is reported as "no icon". LOW.**
`ua/main.rs:542-544`: `resolve(..).ok()` drops the reason, and the line is `favicon -> SKIP reason=none`, documented as "no icon declared". A refused picture only counts in `fail=`.
- Input: `<link rel=icon href="file:///home/u/x.png">` on https://a.test/. The wire cannot tell a refusal from no icon. Only the link road writes `file-refused`.

**A4. The host face asks `may_name` with a spelling the parser would read differently. LOW here, for the merge.**
`may_name` (`ha/security/reach.rs:26`) uses `trim_start`, which keeps C0 controls, and does not drop an inner tab. `"\x01file:///x"` and `"fi\tle:///x"` fall in the `_` arm and are allowed on `Road::Other`.
- AETHER.ELF is not affected: both callers pass the parser's serialized form (`ha/net/pageaddr.rs:38`, `ha/net/fetchseq.rs:313`).
- At e01e4e38d, `Initiator::leads` (security/initiator.rs:56) and net/mod.rs:178 use the same weak trim. Link clicks there go through `images::resolve` first; what it returns when parsing fails, and the other callers, were not traced.
- QUEUE's AETHER-ELF-REACH-MERGE already names this for `may_name`. Add `leads` and net/mod.rs:178 to it. Better: strip as the URL parser does inside the one function.

**A5. The second lock on redirects stops `file:` only. LOW.**
`ha/net/fetchseq.rs:313` with `Road::Other` lets `ftp:`, `data:` and `about:` through, and the loop does not ask `is_net_scheme` of the next hop. `hop` would treat such an address as plain http. http_core's `next_hop` refuses all but http and https first (redirect.rs:60), so this is not reachable today.

**A6. "Person" on OPEN_ARG means "some program sent it". LOW, outside this delta.**
`ua/chrome.rs:2071` trusts any argument. Lumen's `link_at` puts a markdown link's `(url)` in LINK with no scheme check (user-lumen/src/main.rs, `put(&rest[..q])`), and `open_link` passes it as Aether's argument.
- Input: an AI answer holding `[notes](file:///home/u/secret.html)`, clicked by the person.
- By reading it is normally stopped: a SYS_SPAWN_PATH launch carries origin System, so it is not handed to a running Aether, and a new one drops non-http (A1). `origin::SCOPE` is one global, so a spawn during a door or glass command could read as the person's.
- **If A1 is cured by widening `arg_url`, this road opens.** Lumen should then pass http and https only.

## What was asked, by number

1. **Scheme reading.** `resolve` parses first, then asks `may_name` of `serialize(true)`, whose scheme is already lowered and stripped. Leading controls, tab and newline inside the scheme, upper case, missing slashes, percent-encoding and backslashes all end as `file:` and are refused. Without a scheme, `/etc/passwd`, `//host/x`, `\\host\x` and a bare path stay http(s) on a web page. `C:\x` parses as scheme `c`. Every scheme but http, https and file (`about:`, `view-source:`, `blob:`, `data:`, `c:`) passes `may_name` and then ends as `not-a-file-url` before any read. `/aether:newtab` on a web page is a path of that site.
2. **Roads.** Page strings reach `fetch` only by link, img or image input, and icon; each passes `By::Page`.
   - Absent by reading: linked sheets, `@import` (the importer returns None), CSS `url()` fetches, fonts, media, frames, forms, meta refresh, `srcset`, `<area>`, links in a PDF, and drag or context-menu open. `<base href>` is ignored.
   - `<a download>` has no special arm; the link is resolved and refused like any other.
   - Back, forward, reload and save reuse `page.path` or history entries, which come from loaded pages, not from hrefs.
   - Bookmarks and history hold the page's own final URL. Tabs and line ends are cleaned and titles are escaped (`ua/chrome.rs` `esc_attr`), so a web title cannot plant a `file:` row or markup in the new-tab page, which is itself a file-side client.
3. **Client string.** It is `page.path`: the final URL after redirects, or the asked URL on a failure. A volume path starts with `/`, so it cannot read as http. An error page for a web address keeps the web address. A redirect to `file:` is refused, also for a picture on a file page. A `data:` page never opens.
4. **Person roads.** Argv, the address field and OPEN_ARG are not reachable from page content inside Aether. See A6 for other programs.
5. **Tests.** The refusal test needs the new `By` argument, so it cannot compile on the old code; with the question removed it would go red, by reading. The redirect row would be red on the old `navigate` (the stub hop ends `no-host`, not `redirect-refused`); in the real program http_core already refused it. No test: each call site (A2), history and new-tab, `arg_url`, OPEN_ARG. reach.rs has no test of its own here; e01e4e38d's file has one.
6. **Guarded files.** `git diff --name-only` lists 10 files. None is player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy or video/text.rs.

**Match with e01e4e38d.** `Road` and `may_name` are the same text (diffed): same name, signature and behaviour. The merge note in QUEUE fits: `page_may_name` and `script` need the host-only cfg.

## Not read
paint.rs, sys.rs and most of ui.rs, theme.rs, txt.rs, sidetabs.rs, tabs.rs, find.rs, scale.rs and downloads.rs (searched for fetch and path use, not read through); the inside of html_core's HTML parser, layout_core, pixel_core, pdf_core and vein_ring3; the URL parser's authority, host and path states; the target JSON; the aarch64 one-instance gate; Quarry's type table; host-face callers of `may_name` at e01e4e38d beyond the grep; the claimed test runs and type-check.
