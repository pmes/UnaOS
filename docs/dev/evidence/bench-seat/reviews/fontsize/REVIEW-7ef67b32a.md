# Review of 7ef67b32a (exec-fontsize, round 7), against 0c13c27ba

By reading only, by SHA. Nothing built, no test run. The strings "shown" in F42 were computed by me, with a small script that repeats
`address`'s arithmetic over the advances of the tree's Noto Sans (the face the `elf_chrome` test uses), without kerning. On a machine the
face is DejaVu Sans or another, so the cut falls a letter earlier or later. Findings start at F42. Line numbers are at 7ef67b32a.

## Verdict

**Yes. 7ef67b32a may replace 0c13c27ba as the tip to merge into the boot tree and to push.** Take both commits, never 2d417c6ad alone.

By reading, a boot with good fonts is at least as sound as at 0c13c27ba. No finding touches the kernel.
F42 and F43 are in AETHER.ELF only. Cure both before AETHER.ELF opens pages nobody chose: F40 is closed for user-info, but the host can
still be shown misleadingly (F42), and hovering a link can now stop the browser (F43, new in this round).

| | Status |
|---|---|
| F39 windowed shell's cells | closed. ui.rs:365-370, trust.rs `Clock::cell` |
| F40 the middle cut hides the real host | closed for user-info; half closed for a host wider than its place: F42 |
| F41 wiring not run | closed. `elf_chrome` is the program's own `main.rs`; it paints header and status line, and clicks the field |

## Findings

### F42. MEDIUM (AETHER.ELF). A host that is too wide is cut inside a label, so the registrable name shown can be another one
`unaos/crates/user-aether/src/elide.rs`, `address`, the last loop: `show(whole.unwrap_or(end))`.

The end is moved to a dot only when two labels are left after that dot. Otherwise the raw end is shown, cut in the middle of a label.
This is the ordinary case, not a rare one. The window is at most 288 px wide (main.rs:118). By `geo` (chrome.rs) the address field then
has 114 px of text at the default 11 px face, and `https://…` takes 47 of them. A top tab has 92 px at most.

| Address | Address field, 114 px |
|---|---|
| `https://notmybank.com/login` | `https://…bank.com/…` |
| `https://signin.bank.com/login` (the real one) | `https://….bank.com/…` |
| `https://wwwwebay.com/login` | `https://…ebay.com/…` |
| `https://login.ebay.com/login` | `https://….ebay.com/…` |

One dot next to an ellipsis is the whole difference. Two smaller forms of the same fault:
- `https://evilbank.co.uk/` in a tab: `https://….co.uk`. A public suffix alone names nobody.
- `https://192.168.10.20/` in a tab: `https://….10.20`. The end of an IPv4 address does not say whose it is. IPv6 likewise.

The status line has 280 px, so there only hosts of some 35 characters or more are cut. The tests accept the fault:
`an_address_shows_whose_it_is` asks at 90 px only that what is shown is some end of the host.

Cure: never show a part of a label. Cut only at a dot. When the registrable domain (psl_core, already linked) does not fit, give up
`https://` and the path mark first; if it still does not fit, show the registrable domain's START and an ellipsis at its end, or only the
ellipsis. Treat an IP address as one label. Test: for every width, what follows the leading ellipsis starts with a dot or is a whole host.

### F43. MEDIUM (AETHER.ELF), new in this round. A link's host of any length is parsed at every paint, and the parser is quadratic on it
`elide.rs` `Address::of` (keeps the whole authority); `unaos/libs/web/html_core/src/url/idna.rs` `punycode_encode`; `main.rs` `overlay`.

`without_middle` shortens only what follows the host. The host goes whole into `domain_to_ascii`, which has no length limit here
(`be_strict` is false). `punycode_encode` goes over the whole label once for each distinct character.
- Address: `https://` + 90,000 different Chinese and Korean characters + `.example/`, some 280 KB, in a page of at most 4 MiB.
- What happens: at least 8,000,000,000 steps, by count, for one paint: many seconds. With the characters repeated up to 4 MiB, minutes.
  The program has one thread, so window and keys stand still meanwhile. The pointer over the link, or Tab onto it, is enough.
- At 0c13c27ba the status line did not parse the link; only a click did.

The builder's 5 MB of user-info is the gentle, linear form: about 1 s a paint in a dev build, and each parse also makes a vector of
4 bytes a character. An untitled tab costs it twice more a paint (its label and its letter, which also clones the tab).

**Cure in one line:** keep the last answer per (address, base, width), and before parsing, when the host's own part (after the last `@` of the
authority) is over 1 KiB, show `scheme://…` and do not parse: no such name can be looked up.
Plainly keeping the first few KiB is NOT safe: with long user-info the real host stands after them.

### F44. LOW (AETHER.ELF). A `file:///` link has a parser of its own, which does not agree with the browser's
`elide.rs` `Address::of`, the first branch.

The branch is meant for the browser's own `url_of`, but links pass through it too and are shown as written.
- `file:///system/doc/keys.html/../../../home/u/x.html`: shown so; a click opens `/home/u/x.html`. `%2e%2e` likewise.
- `file:///` + U+202E + `lmth.elpmaxe.knab//:sptth`: the turning character is drawn raw, so the text after `file:///` reads
  `https://bank.example.html`.

No host is involved and `file://` stays in front. Cure: this branch only for `url_of`'s addresses, links always through the parser; and
write control and bidi characters as percent signs in both.

### F45. LOW (AETHER.ELF). What does not parse, or has an opaque path, is shown raw
`elide.rs` `address` (`middle` when `Address::of` is `None`), and opaque paths.

- `https://bank.example@evil.example:99999/`: a bad port, so it is shown with its user-info. Bidi characters in such a text are raw too.
- `view-source:https://bank.example@evil.example/` and `blob:https://…`: the inner address keeps its user-info.

None of these opens: `resolve` refuses them. The function's own promise ("never the user-info") is not kept, though. Cure: escape controls and
bidi characters in the plain text; for `blob:` and `view-source:` show the inner address by the same function.

## 1. `address`, the forms asked about

The host comes from `html_core::url`, the parser `main.rs` `resolve` uses, and `http_core::url` is the same one (net.rs:7). `authority_end` is a
scan of its own, but only decides what may be left out BEFORE that parse. I looked for a form where it ends too early (tabs and
newlines inside, `\`, missing slashes, relative links, odd schemes) and found none. Links use the same base as `resolve`.

| Address | Host shown |
|---|---|
| `https://bank.example@evil.example/`, `https://bank.example:443@evil.example` | `evil.example` |
| `https://bank.example%40evil.example/` | does not parse (`@` in a host): raw text, does not open |
| `https://evil.example\@bank.example/` | `evil.example/@bank.example/`: `\` is `/` for https, and the browser goes there |
| `https://evil.example./` | `evil.example.`, the dot kept |
| `HTTPS://EVIL.Example/` | lower case |
| `https://[::1]:8080/` | `[::1]:8080` (net.rs refuses IPv6) |
| `https://0x7f.1/`, `https://2130706433/` | `127.0.0.1` |
| `https://bücher.example/` | `xn--bcher-kva.example`, everywhere; mixed scripts therefore never show as look-alikes |
| `evil.example.bank.example.attacker.test` | whole, or its end; subject to F42 |
| bidi or zero-width characters | in a host: refused, dropped by the mapping, or `xn--`; in path, query, fragment: percent signs. Raw only in F44, F45 |
| `data:`, `about:`, `javascript:` | the scheme, then the text; no host is made up |

Panics: every slice is at an index from `char_indices` or next to an ASCII byte. `scheme.truncate(16)` is on ASCII. The subtractions
cannot pass zero. I found none that can panic.

## 2. Where addresses are shown

Through `address`: the field when not edited; an untitled tab's label and letter, both layouts; the status line for a hovered link, a Tab
focus, what was loaded, "not found", "cannot open" and "download: cannot read"; the new-tab lists; the error page; the refused PDF's page.
The field while edited holds the whole true text, user-info included. There is no suggestion list and no permission prompt.

Not through it, none of them a host: a PDF without a title is titled by the last piece of its address (pdf.rs:217-221); downloads show the
file name (chrome.rs:931, 950). The serial lines write the first 48 to 80 bytes of an address raw, user-info included (main.rs `nav`,
`hover`, `focus`; net.rs `url=`): a password in an address stands in the log. That is older than this round.
Page titles are the page's own words, as in every browser.

## 4. font_core and the kernel

- `cells` is a u32 set back to 0 at 64: no overflow, no division. Every 64th cell is a full question, so records do age: 65,536 cells for the
  first wait. Nothing reaches full weight by accident; an empty text counts as a cell, which is harmless.
- Text of at most 4 bytes is checked for being one character. Longer text pays one comparison.
- `draw_char_with` now counts one up, and at every 64th cell makes one comparison for each face. With good fonts `forgive` returns at once.
  It runs before any face or atlas index is taken, so what it throws away is not in use.
- No new indexing, allocation or loop on the kernel's road. No new panic found.

## 5. The test and the build

`elf_chrome` compiles `main.rs` itself, with the header's tests in `chrome.rs`. It compares painted pixels, for both layouts, and reads the
caret after real input events. It does not cover F42: no case compares two hosts that end alike.
7ef67b32a is the only commit after 2d417c6ad; it names `String` in full in paint.rs. By reading I found nothing else missing at the tip. The
builder reports type checks for both arches. The targets have `os: none`, so `sys()` and `arg_url` work as before in the program.

## 6. Guarded files and registry

`player.rs`, `keymap.rs`, una-abi, `xhci/mod.rs`, quartzite, bandy and `video/text.rs` are not in the diff 48f9cd707..7ef67b32a.
`kernelwall.registry` differs from 48f9cd707 by one added line, the `raise crate:font_core` row (ceiling 1097447, SR10619), in the form of its
neighbours. I did not recount the size.

## Not read

`theme.rs`, `store.rs`, `style.rs`, most of `ui.rs`, `history.rs`, `sidetabs.rs`, `omnibox.rs`; the IDNA tables; `edit_core`; the kernel's callers
again; `sizes_fuzz.rs`; the rest of LEDGER and `sites.txt`. How bidi text is laid out in the status line (F44) was not traced in font_core.
The host browser (HOSTADDRESS) was not reviewed.
