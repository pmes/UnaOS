# Review of 0fcd6035b (exec-fontsize, round 11), against 67d152181

By reading only, by SHA. Nothing built, no test run. Line numbers are at 0fcd6035b. `chrome.rs`, `main.rs`, `net.rs`, `style.rs` are in
`unaos/crates/user-aether/src/`; `fetchseq.rs` is in `handlers/aether/src/net/`. Findings start at F56.

## Verdict

**Yes. 0fcd6035b may replace 67d152181 as the tip to merge and push.** By reading, no sub-resource of an `https` page can be asked for over
`http`, at the first request or at any redirect. No finding blocks.

Cure F56 and F60 before AETHER.ELF opens pages nobody chose. F60 is older than this branch's round and lies in shared code.

| | Status |
|---|---|
| F52 `http` pictures on an `https` page | closed. `subresource` main.rs:506, `fetch_secure` net.rs:359, `Elf::next_hop` net.rs:337 |
| F53 the mark is not explained | closed. chrome.rs:2137, 2144; the sentence is the ordered one. Left over: F58 |
| F54 the browser's error page is marked | closed. `Page::own` is set only at main.rs:534, from "nothing was read" |
| F55 no room for typed text | closed for windows of 160 px and up. chrome.rs:475-482, `bar`. Under 160 px beside the side column it is not held, and the papers say so |

## The roads of a request

In the program every page request ends in `net::fetch_by` (net.rs:371). It has two callers, `net::fetch` and `net::fetch_secure`. `main.rs` `fetch` has
four callers: `subresource`, `load`, `chrome::download` (957) and the probe beside the page (1034).

| Road | What happens | Through `subresource`? |
|---|---|---|
| `<img>` | `image_inputs`, main.rs:1184-1198; the first 30, no `loading=lazy` | yes |
| `<input type=image>` | the same loop | yes |
| Icon, declared or `/favicon.ico` | `favicon`, main.rs:588 | yes |
| Redirect of a sub-resource | `next_hop` upgrades each hop when `secure` is set; the final address cannot be `http` | yes, by net.rs:337-343 |
| Style sheets, `@import` | only `<style>` text is read (style.rs:205-211); the import hook answers `None` | no request |
| CSS `url()`, `@font-face` | I found no caller that fetches one | no request |
| Scripts | the program runs none, fetches none | no request |
| Frames, objects, embeds, media | not fetched, so there is no nested page to judge | no request |
| Prefetch, meta refresh | not implemented | no request |
| Forms | no submission is implemented; a submit button is only painted. The leak from an `https` form to `http` does not exist yet | no request |
| Links, address bar, Back, Reload | `load`: the page itself | not a sub-resource |
| Redirect of the page itself, `https` to `http` | followed; the final address becomes the page's path, so it is marked and its pictures load as an `http` page's | not a sub-resource |
| PDF | the page's own bytes. No request comes from inside a PDF that I found | not a sub-resource |
| Ctrl+S | asks the network again for the page: **F56** | **no** |
| A file beside the page | volume only (`!is_net`, chrome.rs:1034) | not a request |

## `subresource` itself

- **Scheme used:** that of `page.path`, the address after all redirects. `image_inputs` runs after the page is replaced, so it is the right page.
- **Ports:** `http://h/` and `http://h:80/` go to 443. `http://h:8080/` goes to `https` on 8080. `http://h:443/` goes to `https` on 443.
- **Failure:** DNS, connect, TLS, certificate, redirect: all end in `Err`. There is no way back to `http`. The picture shows its `alt`, the tab its letter.
- **`data:`** pictures are skipped before the road, as before (so they are not shown). `blob:` does not resolve. Neither makes a request.
- **Bad certificate:** cannot be clicked through, so there is no such page.
- **`file:`** pictures named by a network page are read from the volume. The builder wrote this down. With no script and no form I see no way for the page to learn the result.

## Findings

### F56. LOW-MEDIUM. Saving an `https` page can fetch it over `http`, and nothing says so
chrome.rs:1351-1356, 957; main.rs:477-479.

- Case: `https://a.example/report` is on view, without a mark. Ctrl+S calls `download(page.path)`, which asks again through the plain `fetch`. If the
  server now redirects to `http://`, the bytes come over plain TCP, where anyone on the path can change them. The status line says "saved report to Desktop".
- It needs a redirect by the `https` server itself; someone on the network cannot cause it.
- `docs/dev/evidence/fontsize/sites.txt:132-133` says `download` reads the volume. That holds for links (`is_download`), not for Ctrl+S.

Cure: in `download`, for a page that came over `https`, use `net::fetch_secure`. Correct the line in `sites.txt`.

### F57. MEDIUM for comfort, not for safety. An `http`-only picture host that drops port 443 stops the browser
main.rs:537, 1184-1198; `vein_ring3/src/net.rs`:14, 70 (300 tries of 50 ms).

- Case: an `https` page holds 30 pictures at `http://old.example/`, whose firewall drops port 443 silently. Each picture now waits up to 15 s to connect.
  They load one after another, on the one thread, before the page is laid out: up to about 7.5 minutes with no page and no answer to a key.
- At 67d152181 the same page loaded at once over `http`. A hostile page could already cause such a wait; now an ordinary old page can.
- A host that refuses the port fails at once.

Cure: within one load, remember the host and port that did not connect, and refuse the rest at once; or give all pictures of a page one shared deadline.

### F58. LOW. A press on the note goes through to the page under it
chrome.rs:1318-1322, 379-382, 2144.

- Case: a click on the mark holds the note open. It lies over the top of the page. A person clicks the note to put it away. `over()` does not count the
  note as chrome, so the press also reaches the page, and a link under the note is followed. A page can place a link there, but cannot open the note.

Cure: a press while the note is held closes it and is spent, as the menu does (chrome.rs, the arm "a press outside the open menu").

### F59. LOW. Two sentences in the code say more than the code does
- main.rs:503-505: "nothing on a page without the header's mark came over `http`". A `file:` page has no mark, and its `http` pictures are fetched as they
  are. Case: a page saved with Ctrl+S to the Desktop and opened there. The rule as ordered speaks of `https` pages only, so this is not a breach. Either say
  "on an `https` page", or put the owner the question whether volume pages should follow the same rule.
- net.rs:342-343: the comment speaks of the `http` twin, but the test also refuses an `https` answer that redirects to its own address. Case: an image
  server that sets a cookie and redirects to the same address. At 67d152181 the second request brought the picture; now it fails. Cure: refuse only when
  the target was `http` before the upgrade.

### F60. MEDIUM, older, outside this delta. A page's pictures carry the person's `SameSite=Strict` cookies
fetchseq.rs:296, 306, 316; net.rs:262-264; `http_core/src/cookie.rs`:472-477.

- Every fetch, a picture too, counts as a top-level navigation and overwrites `seq.site`.
- Case: `https://evil.example/` holds two pictures at `https://bank.example/`. The first is cross-site: it sends the `Lax` cookies, which a picture must not.
  It also sets `seq.site` to `bank.example`. The second therefore counts as same-site and sends the `Strict` cookies as well. A site that changes
  something on a GET, trusting `SameSite`, can be driven by any page.
- This round makes it neither better nor worse: a page could always write `https` itself.

Cure: tell the sequencer that the fetch is a sub-resource; compare with the page's site, set `top_level_navigation: false`, and leave `seq.site` alone.

## F53 to F55, more closely

- **The note** opens only from the pointer over the mark, or a click on it (`Hot::Warn`, chrome.rs:1258, 1309). Page content cannot open it. It is painted
  after the page and only while the mark shows. A new page or another tab puts it away.
- **Imitation:** a page can draw a similar box in its own area, as it can draw anything. It cannot draw in the header, where the mark stands.
- **Own pages:** the error page is known by the flag `Page::own`. The new-tab page is known by its internal path, which shows as an empty address. A network
  page's path is always its full `http` or `https` address, so it cannot pass for that one. A link to `file:///aether:newtab` only opens the real new-tab page.
- **Tabs:** `unpark` takes the flag from the tab's own page (740).

## Panics, unsafe, files

- I found nothing new that can panic. `page.get(..6)` is safe at any character. The note's width stays at 1 or more, and `rrect` and `label_at` clip to the window.
- No new `unsafe`.
- The guarded files (`player.rs`, `keymap.rs`, una-abi, `xhci/mod.rs`, quartzite, bandy, `video/text.rs`) do not appear in 48f9cd707..0fcd6035b.
- Nothing under `unaos/crates/kernel` or `unaos/libs` (so not font_core) changed in 67d152181..0fcd6035b.
- The test network (`stand.rs`) is compiled only under `cfg(test)`. It uses the program's own `next_hop` and `navigate`, so the tests do exercise the rule.

## 5. One piece, or split?

By reading, the whole branch 48f9cd707..0fcd6035b can go in as one piece; I see no reason that requires a split. No kernel source file changes. What a boot
feels is font_core, which the kernel links. That part was read at 1483eae0e and 0c13c27ba, and again at 7ef67b32a, and has not changed since. The later rounds
touch AETHER.ELF, `psl_core`, tests and papers, so a fault there costs the browser and not the boot. A split would also be awkward: the browser uses the
engine's new frames and shares, and 2d417c6ad does not compile without 7ef67b32a. The price of one piece is a coarse revert: if text goes wrong on the metal, taking
out the merge also takes out the browser's address rules. The commits after 7ef67b32a do not touch font_core, so 7ef67b32a is a natural second merge point if the seat
wants one. For the next work I would start a new branch: browser rules no longer belong under the name FONTSIZE. One caution: `hw-rmbp` does not
contain 48f9cd707 (their merge base is c2d86af47) and is 44 commits further on. Merging there brings much more than this branch. This review judges only the branch over
48f9cd707.

## Not read

TLS and certificate checking in vein_ring3; the kernel's connect and its own time limit, so the 15 s in F57 is the program's upper bound; most of `paint.rs`, `store.rs`,
`ui.rs`, `theme.rs`, `sidetabs.rs`, `omnibox.rs`; the inside of `pdf_core`; layout_core and css_core (for the CSS roads I looked for callers of the fetch functions, not
through those crates); the middle of the URL parser beyond the scheme change; the font_core part, for which I rely on the earlier reviews. A trial merge into another
branch was not made. Nobody has reported seeing the note on a screen.
