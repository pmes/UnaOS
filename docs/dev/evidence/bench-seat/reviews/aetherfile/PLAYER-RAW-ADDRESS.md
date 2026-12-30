# PLAYER-RAW-ADDRESS: can a web page make the player open a file of this computer?

Read by sha at 042fd5a6d. BY READING ONLY: nothing was built or run. What was not read is listed at the end.
Paths: `aether/` = handlers/aether/src/, `stria/` = handlers/stria/src/, `shell` = vessels/aether-shell/src/main.rs.

## Answer

Yes, by reading, on two roads. No spelling of `file:` does it; the two roads are addresses that never say `file`.

| | Road | Opens a file | Page learns | Severity |
|---|---|---|---|---|
| A | `mediasource:/path`, straight on an https page | yes, any path | little (see A) | MEDIUM |
| B | a bare path on a page whose own address is opaque (`data:`, any `x:...`). An https page can get there: see C | yes, any path | nearly everything: pixels, sizes, duration, file exists or not | HIGH |
| C | the shell's error page writes the address into its HTML unescaped | (makes B reachable) | runs the page's script at a `data:` address | HIGH |

**The cure in the brief is not enough by itself.** `may_name` says yes to every unknown scheme and to no scheme at all for
`Road::Other` (aether/security/reach.rs:32-39), so it passes both `/home/u/x.mp4` and `mediasource:/home/u/x`. Also,
`reach::scheme` does not exist at this sha.

## The common path

1. aether/media/mod.rs:534 `source_for` -> aether/images/mod.rs:515 `resolve(base, src)`. Raw text comes back if the base does
   not parse, if `join` fails, or if src starts with `http://`, `https://`, `data:`.
2. media/mod.rs:641 -> aether/security/mod.rs:858 `subresource_url` -> `page_may_name(.., Road::Other)`, then mixed content and
   the page's own CSP. So a reach check IS already made here; it is too weak, not missing.
3. media/mod.rs:646-650. http(s): fetched, the player gets `file://<cache>/<sha256>`. Anything else: the string as it is.
4. `MediaPoster` is queued on load with no click (media/mod.rs:456); shell:686 fires it on the bus.
5. stria/media_bus.rs:243-262: a `mediasource:` key goes to `MediaSourceFeed::for_url`.
   Else media_bus.rs:195 `open` -> :104 `local_path`: strips exactly `file://`; refuses anything else holding `://`;
   **takes everything else as a bare path** (:111) -> :203 `file_at::open` -> `std::fs::File::open`
   (libs/gneiss_pal/src/dsp/file_at.rs).

The base is the page's own address (aether/lib.rs:228, :1902; js/html.rs:1794). `<base href>` is never read for media.

## A. `mediasource:` on an ordinary https page

`<video src="mediasource:/home/u/x">` (or `<source src>`, or `<audio>`; `mediasource:file:///home/u/x` too).

- `mse::by_url` (media/mse.rs) knows only `blob:` addresses it minted, so this falls through to `source_for`.
- It parses as an absolute URL, unchanged. `may_name`: unknown scheme, `Road::Other` -> true. Not remote -> passed as it is.
- stria/media_source.rs:32 `journal_path` strips `mediasource:` and an optional `file://`; :98 `File::open`; :101-102 reads the
  WHOLE file into memory.

What the page learns: the bytes are read as journal records (unaos/libs/media/demux_core/src/fragment.rs:863).
- Most files: bytes 1..5 read as a huge record length, so it waits for more. No event. Same as a missing file.
- Some files give an `error` event, where a missing file gives none: those whose bytes 1..5 are a small length and whose first
  byte is not 1..12 (by arithmetic, an MP3 with an ID3v2.4 tag over about 275 KB). A narrow "it exists" answer.
- A real journal of another tab (`<cache>/mse/<pid>-<id>-<n>.umse`, media/mse.rs:131) would open as that film, with its
  pictures. The page must guess the home folder, pid and counters.
- Harm without reading: a very large file is read whole into memory. `File::open` on a FIFO would block the one stria-media
  thread, so all tabs lose sound and film.

## B. A bare path on a page whose address is opaque

A base with an opaque path makes `join` of any relative text fail (unaos/libs/web/html_core/src/url/mod.rs, `State::NoScheme`),
so `resolve` returns the raw text. `may_name` sees no scheme -> true. Stria takes it as a bare path and opens it.

What the page learns:
- Pixels. `drawImage(video)` reads the frame (aether/js/canvas.rs:981) and `getImageData` (:852) has no taint check; I found no
  origin-clean flag for canvas anywhere under aether/. WebGL reads the frame too (js/webgl.rs, `Some("video")`).
- Width, height, duration, all events, `requestVideoFrameCallback`.
- For ANY file, not only media: `video.error.message` is Stria's own text (js/html.rs:1986-1998 from media/mod.rs:1080), which
  is `<path>: <the OS's words>` (media_bus.rs:203-206). That tells apart missing, no permission, and "there but not media".
- Not the text of a non-media file, and not sound samples (`captureStream` is refused; no `createMediaElementSource` found).

Which pages have such an address?
- Same-engine frames (about:blank, srcdoc) and `window.open` windows: no. `scan` walks only the main document.
- Frames in an engine of their own: no. Their media requests are dropped (aether/remote_frame.rs:290-291).
- `<base href>` of garbage: no, not read.
- Top page at about:blank: the shell loads one only at shutdown (shell:398).
- `blob:` top page: opaque as well, same as `data:`.
- Top page at `data:` or any made-up scheme: YES, through C.

## C. How an https page gets there

1. Script sets `location` to `data:text/html,<markup>`. aether/js/window.rs:741 `navigate` has no scheme rule. An opaque path
   keeps `<`, `>`, quotes and spaces as they are (html_core url, `State::OpaquePath`, C0Control set).
2. aether/security/initiator.rs `leads` refuses only `file:`.
3. shell:468 fetches it. aether/net/mod.rs:137 `normalize_url` makes `https://data:text/html,...`, which fails (bad port); with
   `://` inside, the text goes as it is and an unsupported scheme fails too.
4. shell:476 -> aether/lib.rs:1726 `load_error_page` puts the address into the HTML **unescaped** and loads it AT that address.
   `error_html` (shell:184) does the same.
5. The loader runs its scripts. The page is now the attacker's markup at an opaque address, with no CSP. Road B is open.

No click is needed that I could find. C is a hole of its own, whatever the player does.

## Each spelling

"Opaque" = the page is at `data:` or like it (B). The answer is for `<video>`, `<audio>`, `<source>`.

| Spelling | https page | Opaque page |
|---|---|---|
| `\x01file:///etc/passwd` | parser trims it -> `file:///..` -> refused | same, refused |
| `fi\tle:///etc/passwd` | parser drops the tab -> refused | same, refused |
| ` file:///x`, `FILE:///x`, `file:/x` | -> `file:///x` -> refused | same, refused |
| those with a host that does not parse, `\x01file://[x/..` | raw, passes `may_name`; Stria refuses (`://`) | same |
| `/etc/passwd` | `https://site/etc/passwd`, no | **OPENS** |
| `//host/x` | `https://host/x`, no | **OPENS** `/host/x` (`//etc/passwd` is `/etc/passwd`) |
| `//[x/../../etc/passwd` (join fails) | raw, but needs a folder `/[x`: no | same |
| `C:\x` | `c:\x`, a relative name here; would open on a Windows host | same |
| `a/b.mp4` | `https://site/a/b.mp4`, no | **OPENS**, relative to the browser's working folder |
| `%2Fetc%2Fpasswd` | a name on the site, no | not decoded: a file literally so named, no |
| `file%3A///x` | a name on the site, no | needs a folder `file%3A`: no |
| `data:...` | raw; a relative name that is not there: no | same |
| `mediasource:/x` | **OPENS** (A) | **OPENS** |
| redirect to `file://` | refused, unaos/libs/net/http_core/src/redirect.rs:60 | same |

`/etc/passwd` itself opens but is not media: the page gets only the error text.

## `<track src>` and `poster`

- `<track src>`: does not open. media/tracks.rs:190 asks `may_name` and :192 strips exactly `file://` from the same string, so
  what passes the first cannot match the second. A bare path ends at :208 as an error. No caption text leaks.
- `poster`: does not open. media/mod.rs:658 keeps an address; it is only looked up in the page's picture store
  (images/mod.rs `get`), and only `data:` is decoded there. It is never sent to Stria. (`SMessage::MediaPoster` carries the
  film's address, not the poster's.)

## Smallest cure, in order

1. **Before the player, an allow list, not `may_name` alone.** After media/mod.rs:641, go on only if the address PARSES and its
   parsed scheme is http, https, or `file` on a page that is itself `file:`. Everything else is an `error` event. A
   `mediasource:` key must come only from `mse::attach`, never from an attribute. This closes A and B.
2. **`resolve()` fails closed**: return `Option` (or an empty address) when the base does not parse or `join` fails. This closes B
   for every caller. It does NOT close A. Keep absolute addresses working when only the base is bad.
3. **Escape the address and the error in `load_error_page` and `error_html`**, and refuse a page's own top-level navigation to
   anything but http(s) (and `file:` from a file page). This closes C.
4. `reach::may_name`: read the scheme with the URL parser, and make `Road::Other` refuse unknown and missing schemes. Its unit
   test today expects the opposite (`nosuch:x`, `x.js`, `""` allowed for Other).
5. Second wall in Stria: `journal_path` accepts only files under the media cache's `mse` folder. `local_path`'s bare-path arm
   is worth closing, but other senders were not checked.
6. Separate: canvas has no origin-clean flag, so web film from another site can be read back as well.

Tests to ask for: both opening rows on an opaque page, `mediasource:` on an https page, and an error page for an address with
markup in it.

## The OS's own browser, unaos/crates/user-aether

**Player: NO. Still-picture decoder: YES.**

- No media: no player, bus or demux crate in Cargo.toml; src/style.rs:10-11 says "no images or media yet" (the images part is
  out of date).
- Page addresses do reach `pixel_core::decode`: `image_inputs` (src/main.rs:1128, :1142-1144, `<img>` and image inputs) and
  `favicon` (:528, :543-550).
- **Beside the question:** `resolve` (:438-449) accepts `file:` whatever page asks, and `fetch` (:453) then reads the volume. So
  by reading, a network page's `<img src="file:///...">` opens and draws a file of the machine. I saw no page script in this
  program's crates, so no way back to the page was seen. LOW, but the host's rule is absent here.

## Not read

- Nothing was run; no road was tried.
- The demuxers and decoders after the open, beyond a grep for file opens and external references (none seen in demux_core's
  reading code).
- html_core's host parser and IDNA. The `//[x/..` row rests on the path needing that folder.
- The macOS and GTK faces, vessels other than aether-shell, and other senders of `PlayMedia` (Matrix's finder).
- Service workers, the Navigation API and CSP beyond the lines cited. The page's own CSP `media-src` may stop A on pages that
  set one; an attacker's page sets none.
- Whether fetches from the opaque page to the attacker's site have any further gate.
- user-aether's net.rs, pdf.rs and link following.
