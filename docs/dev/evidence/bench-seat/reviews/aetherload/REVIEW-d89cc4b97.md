# Review of 10294acfb..d89cc4b97 (AETHERLOAD round 4), by reading only

Nothing was built or run. Paths are at d89cc4b97. `aether/` = `unaos/crates/user-aether/src/`. Findings continue from L19.
What the QEMU run showed is the builder's record (`docs/dev/evidence/aetherload/runs.txt:88-114`), not mine.

## Verdict

- **Push d89cc4b97: yes.** It is a fast-forward of 10294acfb, better than it on every point of the delta, and no guarded or kernel file is in it.
- **Is the program's side ready to merge once the kernel closes sockets: not yet.** Cure L20 first (small), and L21 with it (one wrong sentence).
  L22 to L25 can follow. Still owed from the last review: one run of TLS in a worker, and one start on aarch64.

## Findings

### L20. MEDIUM. A page that arrives under a focused, untouched field writes its raw address there, user-info and all
`aether/chrome.rs:499-506` (`show` calls `focus_omni`), `517-522` (the text is `self.url` as it is, caret at the start), `2177-2212` (a focused field paints its buffer, not `address()`);
`aether/net.rs:683-684` (the page's path is `serialize(true)`, which writes the user-info: `html_core/src/url/mod.rs:932-945`); `http_core/src/redirect.rs:51-73` (a redirect may name an address with user-info).

- The rules of `elide.rs` (never the user-info, the registrable domain whole or not at all) hold only for a field without the keys. Until this delta a person had to press Ctrl+L on a page to see its raw address.
  Now the arriving page puts it there by itself.
- **Case:** on `https://mail.example` the person follows a slow link, presses Ctrl+L and waits. The server redirects to `https://mail.example-xxxx...xxxx@evil.example/`. The page comes.
  The field shows `https://mail.example-xxxx...` from its start, and the real host is past its right edge. Evil is `https`, so there is no mark. This is L10 again, with text the attacker chose.
- The same without user-info: `https://mail.example.<long labels>.evil.example/` shows its first labels only. Showing the whole host in a focused field is common; not showing where it ends is the weak part.
- The tests do not cover it: `address_mark_and_page_change_together` uses short addresses, and `every_place_shows_the_real_host` only a field without the keys.
- Cure: make the text for `focus_omni` without the user-info (then also Ctrl+L on any page is right). For a host too long for the field, start the view so that the end of the host is on view. Add one test of each at a commit.

### L21. LOW-MEDIUM. "The lookup of its name failed" is also said when there is no certificate store
`aether/main.rs:608-617`: the sentence is chosen by the number -2 alone. `aether/net.rs:215, 516` and `fetchseq.rs` `gate_fail`: a volume without `roots.pem` answers -2 too, as `tls-no-trust-store`.

- **Case:** an image built without `tools/trust-bundle`. Every https page says "Not found ... the lookup of its name failed. There is no such name, or the network gave no answer, or no connection was free to ask."
  The lookup had worked. The answer is kept until the program ends, so it is said for every https page. Before this delta the page said "could not be read from the network (code -2)", which was vague but not false.
- Cure: choose by the reason (`dns`) and not by the number; let the page's result carry `why`. Give the missing store its own sentence.

### L22. LOW. "Every network connection this computer has is taken" is also said where there is no network
`aether/main.rs:615`; x86_64 `syscall.rs:9248-9249` and aarch64 `syscall.rs:24603-24604` answer -24 for a full table and for no network adapter alike.

- **Case:** a machine whose adapter never came up, and the address `http://192.168.1.1/`. A number needs no lookup, so the connection is asked first. After 5 s the page says all connections are taken and that closing a program frees some. A name gives -19 and is right.
- Cure: a word more ("or this computer has no network"), or the kernel answers -ENODEV (QUEUE SOCKETS4 can carry it).

### L23. LOW. L14 is closed for the roots and not for the intermediates
`aether/net.rs:159-163, 215-217`. When `inters.pem` cannot be read (busy, no memory) the load still answers `Ok`, and an `Ok` is kept until the program ends.

- **Case:** the volume is busy for that one file at the start. Every site that does not send its intermediate certificate then fails for the whole run. It fails closed. `load_ct` has the same shape, but only reports.
- LEDGER SR10737 says "A store that could not be read is read again by the next https fetch", which is not so for this part.
- Cure: keep the store only when `inters.pem` was read or is absent.

### L24. LOW. One failed lookup for want of a socket now costs all of that host's pictures
`aether/net.rs:401-414, 655-664`. A lookup with a full table answers -2, is no longer waited for, and the host is put down as `Gone` for the page.

- **Case:** other programs hold the four sockets for a moment while a gallery loads. The first lookup fails, and every picture of that host fails until the page is loaded again. Before, the lookup was tried for 5 s.
- This is the right trade while each probe loses a socket. It ends when SYS_RESOLVE answers -EMFILE for a full table (already asked for in QUEUE SOCKETS4).

### L25. LOW. While typed text is shown, nothing but the mark speaks of the page, and the mark stands beside the typed text
`aether/chrome.rs:487-489, 2220-2223`.

- **Case A:** the person types `https://bank.example` while a link loads; an `http` page comes. The warning mark stands beside a typed https address. It warns too much, about the right page. Safe, but it can be read as being about the bank.
- **Case B:** the person has typed `https://bank.example`; an `https` page of evil comes. There is no mark, and the typed name stands over evil's page. Signs of the page: the tab's title (evil's choice) and the status line for a while. Signs of editing: the field's halo and caret.
- What the big browsers do (general knowledge, not looked up here): when the text is edited, the security sign is taken away and a neutral one (a magnifier or a globe) stands in its place, so that nothing beside the text vouches for it or against it.
- Here "secure" has no sign of its own, so the missing mark claims nothing, and Case B is no worse than in those browsers. **The house rule is met: the mark is computed from the page alone. The neutral sign is missing.**
- Cure (the owner's choice, since the mark is to be on view at every width): while the text is an edit, draw a neutral glyph in the field and keep the page's warning elsewhere, for instance at the page's edge.

## 1. L10, each order

| Order | What happens | Right |
|---|---|---|
| Focus, then commit, untouched or caret moved | New address, selected; mark and page with it | Yes, but L20 |
| Commit, then focus | The new address | Yes (raw text: older, L20's cure covers it) |
| Typing across the commit | The text stays, Esc leads to the new address (`saved` is moved) | Yes, L25 |
| A character of the old address removed, then commit | Counts as an edit and stays | Yes: it is the person's text |
| Esc before or after the commit | Field closed; the page's address | Yes |
| Redirect chain | Followed in the worker; one commit, at the last hop | Yes |
| Load fails while focused | The asked address over the browser's own text, no mark (`own`) | Yes; the error text uses `address_text` |
| Back or Forward while focused | Same `arrive`, same `show` | Yes |
| Another tab commits | Only the live tab's `going` is read (`main.rs:1106`). Choosing, closing, opening or folding tabs drops the field first (`chrome.rs` `select_tab`, `close_tab`, `new_tab`, `toggle_group`) | Yes |
| A page that moves by itself | user-aether has no meta refresh and no script. A click on a page takes the keys from the field, so a commit under typed text needs link, then Ctrl+L, then typing | No repeated case |

A narrow window hides the mark while the field has the keys (`mark()`, 487-489). That is older and written down, but it means that there a commit of an `http` page under a focused field shows no mark until Esc.

## 2. L11

- The probe was `none_free`: open a TCP socket and close it, to tell "table full" from "no such name". It guarded nothing: no address was refused by it, and it had no part in choosing https. Removing it removes no check.
- `SYS_RESOLVE` is not a new call for the program. The lane's kernel lacked it, and `UNAOS_NETRING3=1` is now in the lane.
- The answer is a fixed block of `RESOLVE_OUT_LEN` bytes, of which 4 are used; the kernel checks the name's length and letters.
- A failed lookup gives its kernel socket back on each path read (x86_64 `smolnet.rs:2152-2192`, `close_own`; `lookup_open` closes when it cannot bind). aarch64 `net_phy.rs:1809-1868` closes on every arm after the open.
- The program's count: `Permit` returns on drop on every path of `resolve` and `connect` (`net.rs:452-464`). In `permit` the waiting numbers go up and down under one lock, and once more after the loop. I found no path that loses one.

## 3. L12

- **BUSY:** true. Only this program's own permits lead to it.
- **EMFILE:** true for a full table, now and after SOCKCLOSE; false without an adapter (L22).
- **ENOENT:** true for a lookup; false for a missing store (L21). All three are plain.

## 4. L13

- All three figures are true, of different things: about 14 MiB is live, 21 is what the heap grew by, 41 was the growth with the old loader. **21 is the right one for the budget**, because freed blocks serve only their own size.
- **Charged before the load: in part.** 12 MiB are always kept (`TRUST_ROOM`, `parts.rs:51`). The other 9 are charged when the load has ended (`net.rs:209`). No picture is decoded during the load, and the load is the program's first job, so the gap matters only when a failed load is repeated later, beside pictures already held.
- With the store loaded, pictures and decoder share about 23 MiB. By my arithmetic a PNG of 2560 x 1440 (16 + 16) is never shown; it was refused with the last count too (28).

## 5. L14 to L19

| | State | Where |
|---|---|---|
| L14 | Closed for the roots, open for the intermediates (L23) | `net.rs:193-219` |
| L15 | Closed | `chrome.rs:694-701`. Steps add up; a sum of 0 gives the load up; one past the end changes nothing |
| L16 | Closed | `parts.rs:425-440, 553-567`, `sockets.rs:78-113`. The page on view goes first; those of other tabs are asked for again from the start (one more GET each) |
| L17 | Closed for the download and the network | `arroyo:10872-10879, 10890`. With `UNAOS_AETHER_PAGES_ENTRY=2` already set the first entry's other knobs are skipped, but the refusals, `UNAOS_TESTF=0` and `--offline` stand on both |
| L18 | Closed | `sockets.rs:90, 135-140`, `aether-pages.py:422`. A true maximum now, and it is called permits |
| L19 | Written down, not enforced | QUEUE TESTFUNASKED |

Outside user-aether the delta has the ledger, the queue, runs.txt, two host test files, `arroyo` (one function) and `aether-pages.py`. All read whole. Beyond L23's sentence I found nothing wrong in them.

## 6. Guarded files

`git diff --name-only a0e53bda7..d89cc4b97` names none of player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs, nor `unaos/crates/kernel`. This delta touches nothing under `unaos/libs` either.

## Not read

tls_core beyond `add_intermediates_pem` and `from_pem`; crypto_core; the decoders; psl_core; edit_core (its `text`, `selections` and `set_selections` are taken at their names); the history model behind `hist.go`;
`stand.rs` beyond the delta; the screens and logs of the lane; LAWS.md. No browser was looked at for L25.
