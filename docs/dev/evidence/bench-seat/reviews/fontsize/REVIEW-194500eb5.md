# Review of 194500eb5 (exec-fontsize, rounds 8 and 9), against 7ef67b32a

By reading only, by SHA. Nothing built, no test run. Line numbers are at 194500eb5. Widths were computed by me with a small script that adds
up the advances of the tree's Noto Sans at 11 px, without kerning; on a machine the face is another, so a limit moves by a few px.
Findings start at F46. `elide.rs`, `chrome.rs`, `main.rs`, `paint.rs` are in `unaos/crates/user-aether/src/`.

## Verdict

**Yes. 194500eb5 may replace 7ef67b32a as the tip to merge and push.** Nothing outside AETHER.ELF, its tests and three documents changed.
By reading, the registrable domain is shown whole or not at all for every host a site can be reached under; the one exception (F48) is a name
that cannot be a DNS name.

Before AETHER.ELF opens pages nobody chose, cure F46 (new in this round) and F47 (older, but the new rule now leans on it).

| | Status |
|---|---|
| F42 cut inside a label | closed. `Address::show` elide.rs:145-177 cuts only at dots left of the registrable domain (170, 174); else the lone ellipsis (172, 176). Left over: F48 |
| F43 long host parsed at every paint | closed. Hosts over 1,024 bytes are not parsed (218-225), nor is long user-info (227-231); taken apart one time (`Addresses`, 90-127). Left over, linear: F49 |
| F44 `file:///` with a parser of its own | closed. 188-191 only without a base; `volume_path` 308-323; `escaped` 339-353 |
| F45 unparsable, `blob:`, `view-source:` | closed for these forms (197-208, 236, 326-336). Left over: F50 |

## Findings

### F46. MEDIUM, new in this round. At the usual width an `http://` page looks the same as an `https://` one
elide.rs:158-168 (the scheme is given up before the labels); chrome.rs:2059-2065 (the field draws only that text).

- `http://notmybank.com/login` and `https://notmybank.com/login` both show `notmybank.com` in the 114 px field. At 7ef67b32a both kept their scheme.
- This is the usual case: the window is at most 288 px wide (main.rs:118) and `https://` takes 38 px of the 114.
- I found no lock, no word and no colour for it anywhere in `chrome.rs` or `paint.rs`. AETHER does open plain `http` (net.rs:95-99).
- What is left to the person: the status line after a load, for 2.5 s (main.rs:139, 542); and the field with the keys, subject to F47.

Who gains: someone on the network path who gets the person onto the `http://` form of a real site. Its name is then shown whole, and nothing is odd.

Smallest cure: whenever the text shown does not begin with its scheme, and the scheme is not `https` (or `file`), put one mark before it, in the
alert colour, for example `!`. Some 6 to 10 px. Count it in `least` (180-184) and `field_need` (chrome.rs:2228), so the header makes room, and
never drop it, not before the lone ellipsis either. The status line and tab labels get it from the same function.
Test: for every width, the `http` and the `https` form of one address differ.

### F47. MEDIUM. The field with the keys shows the END of the address, which the site chooses
chrome.rs:453-458 (`Selection::new(0, t.len())`: the head is the end), 2036-2044 (scrolled until the head is on view). Older than this round;
but now a domain that does not fit shows only `…`, and focusing the field is the ordered way to learn whose page it is.

- Address: `https://a-bank-a-bank-a-bank-a-bank-a-bank-a-bank-a-bank-a-bank-.com/-----https://bank.com`
- Without the keys: `…`. After the click: the last 112 px or so, that is `--https://bank.com`, selected. All buttons stay for such a domain
  (chrome.rs:2213), so the field does not grow either.

Cure in one line: `Selection::new(t.len(), 0)`. All is still selected, typing still replaces it, and the start is on view.
Test: after `focus_omni` and a paint, `scroll` is 0.

### F48. LOW. Two trailing dots: a public suffix is taken for a registrable domain
`unaos/libs/net/psl_core/src/lib.rs` `registrable_domain_with` strips one dot, and `public_suffix_with`, which it calls, strips another.
So `evil.com..` gives `com.`; elide.rs:252-254 takes it over.

- `https://signin.the-bank-of-example.com../` (the parser accepts it): at 114 px `….com..`, and the header makes no room, since `least` is `….com..`.
- Such a name has an empty label, so I expect no lookup to answer; I did not read the resolver. A link can still show it.
- The same function gives the cookie jar and the cache their site. I did not follow that.

Cure: in `registrable_domain_with` give the suffix function the name as it came, or return `None` when `h` still ends in a dot.
A smaller relative: an opaque host keeps its capitals (`foo://a.EVIL.CO.UK/`), the list's rules are lower case, so `CO.UK` counts as the
registrable domain. AETHER opens no such scheme.

### F49. LOW. An address that does not parse is still worked through whole at every paint
elide.rs:235-236: `escaped(&no_user(s))` has no length limit, unlike the parsed road (`tail`, 64 KiB). `escaped` makes a small string for each byte.
The cache does not help: a key over 1 MiB goes as soon as another address is asked for (120-124), and the field asks at every paint.

- Address: `https://x:99999/` and 1,390,000 times U+200B, in a page of 4 MiB. Each paint: some 4 million small allocations and a text of 12 MB.
  By estimate some tenths of a second; not measured. Every pointer movement on the page asks for a paint.

It is linear, not the many seconds of F43. Cure: `head(...)` of the text before `escaped`, and `cut` set.

### F50. LOW. User-info of an address wrapped in an unknown scheme
elide.rs:271-275: other wrappers are opened only around `http:` and `https:`. `jar:ftp://bank.example@evil.example/` has an opaque path and is shown
as written, user-info included. Nothing opens it. Cure: also `ftp`, `ws`, `wss`, or cut at an `@` that follows `//` in any opaque path.

### F51. LOW. When Back leaves the bar, it is the one menu row that is not on view
chrome.rs:174-188 (Back is the 13th row), 2184-2187; `handlers/aether/src/chrome/scale.rs` `Metrics::menu`: a 288 px window holds
(288 - 4 - 8) / 22 = 12 rows. The menu scrolls, but I saw no sign for it in `paint_menu` (1862-1887).
A site chooses this by the length of its domain (some 190 to 220 px at 288). Backspace and Left still go back.
Cure: list the rows that left the bar first. The rows' numbers are used by `menu_item`, so map them there.

## 1. What a person sees

Wide: 280 px, the status line. 114 px: the field with all its buttons. Narrowest: 12 px, the field in a 160 px window with its buttons.
The text for a given width comes from `Address::show`. "Header" says what the field really does at 288 px, where the buttons make room.

| Address | Wide | 114 px | Narrowest | Header |
|---|---|---|---|---|
| `https://notmybank.com/login` | whole | `notmybank.com` | `…` | fits as it is |
| `https://login.bank.example.attacker.test/` | whole | `….attacker.test` | `…` | fits |
| `https://bank.example@evil.example/` | `https://evil.example/` | the same | `…` | fits |
| `https://a.b.c.co.uk/x` | whole | whole; at 92 px `a.b.c.co.uk`; at 50 px `….c.co.uk` | `…` | fits |
| `https://localhost/`, `https://intranet/` | whole | whole | `…` | fits |
| `https://github.io/`, itself a public suffix | whole | whole | `…` | fits |
| `https://192.168.10.20/` | whole | whole; at 92 px without the scheme | `…` | fits |
| `https://[2001:db8::1:2:3]/` | whole | `[2001:db8::1:2:3]` | `…` | fits |
| `https://www.bücher.example/` | `https://www.xn--bcher-kva.example/` | `…` | `…` | the star leaves: `….xn--bcher-kva.example` |
| `https://www.evil.example./` | whole, dot kept | `www.evil.example.`; at 92 px `….evil.example.` | `…` | fits |
| `HTTPS://NotMyBank.COM/login` | lower case | `notmybank.com` | `…` | fits |

- No registrable domain (an IP address, one label, a public suffix): the whole host is the unit, shown whole or not at all (elide.rs:252-254, 0).
- In a 160 px window the buttons leave when that gives room (94 px): `notmybank.com` is then shown.
- The port belongs to what is shown whole.

## 2. psl_core

- The list is in the tree: `src/table.rs`, by its header 6,949 ICANN rules and 3,387 private ones, 10,336 keys, with the source's sha256. I did
  not compare it with the current public list, and it carries no date.
- Private rules count: `bank.com.someone.github.io` gives `someone.github.io`.
- Wildcards and exceptions are handled (`*.ck` and `!www.ck` are among its tests). No rule: the last label is the suffix, so the last two labels show.
- Lookup is a binary search for each label: small work on a host of at most 1 KiB.

## 4. The cache

- Key: the address and what it is relative to, compared whole (112). It keeps the address taken apart, not the text shown; that is worked out
  again for each width and font. So nothing stale can be shown for another address, width or face.
- 33 hosts in turn: each is a miss, one parse a hover. More than 32 untitled tabs on view: a miss for each at each paint, each on at most 1 KiB of
  host and 64 KiB of the rest, plus linear passes over the whole. The square step (`punycode_encode`) is over at most some 340 characters: small.
- Kept: at most 32 entries and 1 MiB of keys; the newest one always.

## 5. The header

- The layout follows the URL of the page as last painted (`field`, 1893), and `hit` reads the same value: a click lands on what was drawn.
- A page cannot drive it. I found no script engine and no meta refresh in this program; redirects run inside one load the person began. A press and
  its release must be on the same control (1410-1413). So no clickjacking road found.
- Buttons leave from the right end of the left group: Back, Forward, Reload never change places among themselves. Between two loads the ends of
  the field and a button can swap; the worst is a click for the field that sets a bookmark.
- Menu rows are added only at the end, so an open menu's numbers hold.

## 6. The field with the keys

It is a buffer of its own with the true address (453-458); caret, click, copy, cut and paste act on that. The short form is never put into a buffer
and cannot be edited. What is on view first is F47.

## 7. Panics, unsafe, guarded files

- Every slice in `elide.rs` is at an index from `char_indices`, next to an ASCII byte, or in a host that the parser leaves ASCII. `registrable`'s
  subtraction cannot pass zero: the domain is an end of the host without its dot. I found none that can panic, F48's form included.
- Nothing quadratic in the address length before the 1 KiB cut. No new `unsafe`.
- `player.rs`, `keymap.rs`, una-abi, `xhci/mod.rs`, quartzite, bandy, `video/text.rs`: not in 48f9cd707..194500eb5.
- Nothing under `unaos/crates/kernel` or `unaos/libs/text/font_core` in 7ef67b32a..194500eb5.

## Tests

The new tests cover every width from 0 to 499 px for ten hosts, with and without port and path, both layouts' field, and F43 to F45. They do not ask
for a difference between `http` and `https` (F46) nor for what the focused field has on view (F47).

## Not read

The resolver and the rest of `net.rs`; `gen_psl.py` and the table beyond its first rows and a few looked up; the IDNA tables; most of the URL parser's
state machine; `edit_core` beyond `Selection`; `theme.rs`, `store.rs`, `ui.rs`, `sidetabs.rs`, `omnibox.rs`; the side layout's widths in numbers;
the text of the LEDGER, QUEUE and `sites.txt` changes. How font work that was put off changes a measured width was only skimmed.
