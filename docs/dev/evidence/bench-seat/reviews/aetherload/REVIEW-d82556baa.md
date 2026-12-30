# Review of d89cc4b97..d82556baa (AETHERLOAD round 5), by reading only

Nothing was built or run. Paths are at d82556baa. `aether/` = `unaos/crates/user-aether/src/`. Findings continue from L25.
What the QEMU run and the tests showed is the builder's record (`docs/dev/evidence/aetherload/runs.txt:116-133`), not mine.

## Verdict

- **Push d82556baa: yes.** It is a fast-forward of d89cc4b97 and better than it on every point of the delta. By reading, no user-info of a page's address reaches a draw call or the clipboard.
- **Is the program's side ready to merge once the kernel closes sockets: after L26.** The house rule (the registrable domain whole or not at all) still fails in the field once the caret is placed; one more click is enough.
  L27 to L31 can follow. Still owed: one run of TLS in a worker, and one start on aarch64.

## Findings

### L26. LOW-MEDIUM. With the caret placed, a long address is cut by plain clipping, and the real host can be out of view
`aether/chrome.rs:2213-2247` (the touched field draws `buf`, scrolled to the caret), `1553-1560` (a second click places the caret), `1171-1174` (keys).

- **Case A, the start:** the page is `https://mail.example.with.many.labels.<more>.evil.example/`. The person clicks in the field, then clicks again near its left (or a double click, or Ctrl+L and Up).
  The field shows `https://mail.example.with.many.la`, cut at its right edge, with no ellipsis. The page is `https`, so there is no mark. Before the second click it rightly showed `….evil.example`.
- **Case B, the end:** the page is `https://evil.example/<padding>/https://mail.example/inbox`. Ctrl+L, then Right: the caret goes to the end and the field scrolls there. With the right padding it shows `https://mail.example/inbox` alone.
- The builder's sentence "placing the caret shows the full address" (and LEDGER SR10735, "it is the whole address") is so only for an address that fits. The text is the page's: the person typed none of it.
- The click is also placed wrongly: the person clicks in the short form (`….evil.example`), and `caret_at` counts in the long text.
- `a_long_host_is_not_shown_by_its_start` presses Right and then checks only `touched()`, not what is drawn.
- Large browsers do much the same after a click (general knowledge, not looked up). The house rule is stricter.
- Cure: while the text is not edited and does not fit, keep the registrable domain on view, for instance by a fixed `….evil.example` before the scrolled text, or by drawing an ellipsis at each cut side and scrolling so that the domain shows on the first caret placement. Add a draw check of A and B.

### L27. LOW-MEDIUM, older than this delta. A `file:` address from a page goes into the field decoded
`aether/main.rs:523` (the path is percent-decoded), `chrome.rs:554-561` (`url_of` does not encode it again), `elide.rs:89-94` (`bare` leaves it), `chrome.rs:1201-1205`, `ui.rs:157-163` (`clip_text` keeps `\n`), `handlers/aether/src/chrome/omnibox.rs:52` (a space means a search).
`resolve` does not refuse a `file:` link on a page of the network.

- **Case A, the clipboard:** a link to `file:///x%0Aecho%20hi%0A`. The page is not found; the field, idle or untouched, shows `file:///x%0Aecho hi%0A`, which is right. Ctrl+L and copy puts three lines on the clipboard, the second being `echo hi`. What is copied is not what is shown. Pasted into a shell, a line may run (I did not read the shell's paste).
- **Case B, Enter:** on `/my notes.html` the field holds `file:///my notes.html`. Ctrl+L and Enter on the untouched text is taken for a search, and the file's path is sent to the search site. That is another host than the page's.
- **Case C, drawing:** with the caret placed, `file:///a%E2%80%AEb` is drawn with the raw U+202E, which the untouched form writes as `%E2%80%AE`.
- No network page is hit: their addresses are serialized, so path and query are ASCII.
- Cure: `bare` writes a `file:` path percent-encoded (controls, spaces, `%`, `#`, `?`, the characters of `escaped`). Consider refusing `file:` links from network pages.

### L28. LOW. "This computer has no network adapter that works" is also said for a pulled cable on aarch64
`aether/net.rs:260`; `unaos/crates/kernel/src/net_phy.rs:2499-2508`, `netring3.rs:206-215`.

- There -19 means no adapter, **or** no link, **or** no lease and no gateway. On x86_64 (`netring3.rs:40-42`) it means no adapter only.
- **Case:** a Pi 4 with its cable out, `https://una.example/`: the page blames the adapter.
- Cure: "this computer has no working network connection: no adapter, no cable, or no address from the network."

### L29. LOW. L24's four retries are skipped when the lookup had to wait for a permit
`aether/net.rs:474-479`. `t0` is taken before `permit()`, and the kernel's answer counts as the network's when 50 ms have passed since `t0`.

- **Case:** a gallery with pictures on two or more hosts. Aether's two permits are out, so the lookup for `p.example` waits 200 ms for one; then the kernel's table is full and it says -2 at once. `clock() - t0` is 200, there is no retry, and all pictures of `p.example` fail. This is the crowded moment that the retry is for.
- The other way round, a name that does not exist but is answered in under 50 ms (a near resolver) is asked five times. Each such host holds one of two picture workers for about 3.75 s; a page that names many of them spends its 20 s and loses good pictures.
- Cure: take `t0` after the permit is given. The test has no other permit out, so it does not see this.

### L30. LOW. The pencil: a dropped one leaves no sign, and one can stand beside text that is the page's
`aether/chrome.rs:373-375, 2262-2268`.

- **Dropped:** with P the width of the page's column, a marked page has mark and pencil from P = 64 + 3 faces, and the mark alone from 50 + 3 faces. In that band of 14 px typed text stands right beside the page's mark, and the thin line is dropped with the pencil. That is L25's case A again, in a very narrow window only (about 83 to 97 px at an 11 px face). Below it both are gone.
  What is left to tell an edit from an address: a caret and no full selection. That is the look of a page's address with the caret placed, too. Cure: draw the thin line whenever the text is edited.
- **Beside the page's text:** Ctrl+L, Right, Backspace on `https://evil.example/` + padding + `https://mail.example/x`: one character is gone and the pencil says "yours" beside words the page chose. It is an edit, and Esc undoes it. Worth knowing with L26 B, no cure asked.

### L31. LOW. On the new-tab page a title stands where an address may stand
`aether/chrome.rs:610-622`. A bookmark or visit without a title is shown by its address; one with a title by the title, in the same look. Tabs do the same (`1839-1845`).

- **Case:** `https://evil.example/` with `<title>https://mail.example/inbox</title>`. Under "Recently visited" stands `https://mail.example/inbox`, just as a real untitled page of mail.example would. The status line tells the truth when the pointer is on it.
- Titles are page content and all browsers show them. Here a list mixes both kinds. Cure: add the registrable domain, dim, after each title in the two lists.

## 1. Where an address is drawn or copied

| Place | Goes through | Right |
|---|---|---|
| Field, idle | `elide::address` (`chrome.rs:2253`) | Yes |
| Field, keys, untouched | the same, of `ch.url` (`2206`) | Yes |
| Field, caret placed | `elide::bare`, then clipped (`538, 2214`) | No user-info; L26, L27 |
| Copy and cut in the field | `bare` text, `clip_text` (`1203`) | No user-info; L27 A |
| Tab without title, its letter, both layouts | `tab_label`, `tab_letter` (`1839-1853`) | Yes |
| "Loading... " | `elide::address` (`main.rs:923`) | Yes, a typed user-info too |
| Link under the pointer, or focused by Tab | `elide::address` with the page as base (`925, 832`) | Yes |
| A link that is not opened, a save that fails | `flash_address` | Yes |
| Bookmarks and visits | `address_text`, or the title | L31 |
| Error pages, all five sentences and the plain one | `address_text`, escaped (`608, 622`) | Yes; also a redirect's target is not quoted, only the address asked for |
| PDF refused | `address_text` (`pdf.rs:293`) | Yes |
| PDF opened, no title inside | the text after the last `/` (`pdf.rs:220`) | No user-info: a serialized web address has a `/` after its host. `https://evil.example/x?u=https://mail.example` is titled `mail.example`; a title, the page's choice anyway |
| "saved <name>" | the last part of the path, or `download` (`downloads.rs:57-63`) | Yes, no host part |
| Copy on a page | the page's text as drawn | Page content |
| Window title | the program sets none from a page | - |

- **"Only the focused field was raw": right** for what is drawn. Its copy was raw as well, and is cured with it.
- The serial lines (`nav`, `loading`, `net`, `hover`) still carry the user-info, password too. That is the wire, not the screen; it is outside the rule as given, but say it to the owner.

## 2. `elide::address` on hard inputs

| Input | Shown |
|---|---|
| `https://a%40b:c@evil.example/`, `https://a@b@evil.example/` | `https://evil.example/`: cut at the last `@` before the first `/ \ ? #` |
| `https://a%40evil.example/` | Does not parse; plain text if it all fits, else `…`. It cannot be loaded |
| `https:\\mail.example\@evil.example` | `https://mail.example/@evil.example`, which is where it goes |
| `https://evil.example./` | With its dot; the domain is counted without it |
| IDN, mixed script | As the parser writes it: `xn--`, the safe form |
| Many labels | The path goes first, then the scheme, then whole labels **from the left**: `….evil.example`. Too narrow for that: `…` alone |
| Bidi and invisible characters | Percent signs in every untouched form |
| IPv6, IPv4, one label, a public suffix | One piece, whole or `…`; the port stays with it |
| `javascript:`, `data:` | Scheme and text, cut in the middle, no host claimed; they are not opened |
| `blob:`, `view-source:` around an address | The inner address is taken apart too, at most three deep |
| Only spaces | As a link: the page's own address, where it leads. Typed: Enter closes the field |

I found no input for which the untouched form shows a wrong host.

## 3. Enter on the page's untouched text

- For a page of the network: the same scheme, host, port, path and query, without the user-info. `bare` cuts at the last `@` of the authority, and a serialized address has no other `@` there. The host cannot change.
- **The credentials are dropped silently, and that is right.** Nothing is lost: this program sends no Authorization header (`net.rs:561-569`), so they were never sent.
- For a file whose path has a space it goes to the search site: L27 B.

## 4. The pencil and the mark

The mark is never hidden while the pencil shows, wherever the page has one: without the mark the pencil's condition is the mark's own. That holds because `WARN_W` and `EDIT_W` are both 14 (`165, 167`), which nothing enforces; a larger `WARN_W` alone would break it.
The hit area of the mark still ends where the mark ends (`1360`). A page's arrival under typed text keeps the text, and moves `saved` and the mark.

## 5. The gate test

- **Real.** Each text given to `Txt::draw` is written down, the one function through which page, header and status line draw (its seven call sites, by search). It looks for the user-info in each text and for the host in all of them, on some fifteen roads, in both tab layouts. The builder's go-red is on record.
- What escapes it: a road the test does not walk (it lists roads, not call sites), such as Ctrl+S, a parked tab, a second launch's address, a narrow field; a text drawn in pieces; the clipboard, but for the one `buf` check; a cut domain with no user-info (L26), which is not what it asks.
- A new draw site on a road that is walked is caught. One on a new road is not, until someone adds the road. A type for "text fit to be drawn", made only by `elide`, would close that; not asked for now.

## 6. L20 to L25

| | State | Where |
|---|---|---|
| L20 | Closed for a page that arrives and for Ctrl+L; open once the caret is placed (L26) | `chrome.rs:525-542, 2204-2212` |
| L21 | Closed | `net.rs:799`: chosen by the reason. The sentence is true for a missing and for an unreadable store |
| L22 | Closed on x86_64; too narrow a sentence on aarch64 (L28) | `net.rs:453-457`. `no_adapter` is asked once per wait, for a page only. With an adapter it is a real lookup of `localhost`, bounded by the kernel |
| L23 | Closed | `net.rs:201-233`. The old store serves until a better one is read. While the intermediates stay unreadable, each https page reads the whole store again under the lock, and other https fetches wait for it: slow, not wrong |
| L24 | Closed for the plain case; L29 | Bounded: 4 more, 250 + 500 + 1000 + 2000 ms, within the page's 20 s; each wait asks `tick`, no permit is held. On a worker only: the window's thread makes no fetch, and `tick` is false there |
| L25 | Closed but for L30 | `chrome.rs:2262-2268` |

The page itself gets no retry of its lookup; its sentence names all three causes, which is true.

## 7. Guarded files

`git diff --name-only d89cc4b97..d82556baa` has ten files: the ledger, runs.txt, two host test files, five files of user-aether and `aether-pages.py`. None is guarded, none is in `unaos/crates/kernel` or `unaos/libs`. From a0e53bda7 on, none of player.rs, keymap.rs, una-abi, xhci, quartzite, bandy, video/text.rs or the kernel either.

## Not read

`html_core::url` (its parsing and serializing are taken at their contracts); psl_core beyond `registrable_domain`; edit_core beyond `new`, `move_cursors` and `motion_target`; the kernel beyond the lookup's answers; the shell's paste; `txt.rs` beyond the delta (so whether U+202E turns the text when drawn);
layout_core; tls_core; `sidetabs.rs`; `stand.rs` and `wiring.rs` beyond the delta; `keys.html`; the screens and logs of the lane. LAWS.md was read. No browser was looked at for the comparisons.
