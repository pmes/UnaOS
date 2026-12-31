# Merging exec-aetherjoin into the boot tree

For whoever merges exec-aetherjoin with exec-join. The conflicts are those with exec-join 853a465c8 (`git merge-tree`, 2026-12-30); nothing here was built joined. This tree holds
exec-aetherload, exec-readers 2dd21cac8 and exec-sockclose 1aa086e86. docs/dev/evidence/readers/JOIN.md still holds for the kernel's files and
the registry (its J1, J3); its J2 is done here for Aether and replaced by this file.

**`resolve` MUST NOT SURVIVE THE JOIN, IN ANY FILE OF user-aether. IT TURNS `file:` INTO A PATH FOR WHOEVER ASKS, SO A PAGE OF THE WEB CAN READ
THE PERSON'S FILES AND SHOW THEM. IF THE JOINED TREE DOES NOT BUILD WITHOUT IT, A CALL SITE WAS LOST: CURE THE CALL SITE.**

## What is here already (review L33)

The safe functions stand in two files of the boot tree that need nothing else of it, so they were brought in:
- `handlers/aether/src/security/reach.rs`: byte for byte exec-join's.
- `handlers/aether/src/net/pageaddr.rs`: exec-join's but for its last test, `each_caller_asks_its_own_road`, which names the callers as they
  stand here. Git takes ours; if it asks, ours.
- `resolve` is gone from main.rs, and `is_net` from net.rs (it is pageaddr's).

| Call site | Was | Is |
|---|---|---|
| parts.rs `begin`, a picture or an image input | `crate::resolve(&page.path, s)` | `net::picture(&page.path, s)`, on the window's thread, before anything is queued |
| parts.rs `icon_of` | `crate::resolve(&page.path, href)` | `net::icon(&page.path, href)`; a refusal is said as `favicon -> SKIP reason=file-refused` |
| main.rs `follow`, a click and Enter | `resolve`, for any asker | `follow_link`: `net::link`, asked for by the page (`asker`) |
| main.rs `follow`, the command line | the same | `open_given`: `net::given`, asked for by the person |
| chrome.rs, the address field and a second launch | `crate::follow(.., Asker::Person)` | `crate::open_given` |
| chrome.rs, the look for a file beside the page | `crate::resolve(&page.path, &u)`, then `read_volume` | `crate::net::given(&page.path, &u)`, then `read_volume` |
| main.rs `leads_to`, the status line | `resolve` | `net::link`; it opens nothing |
| net.rs `arg_url` | `is_net` | `pageaddr::opens_at_launch` |

## The conflicts

exec-join 853a465c8 holds exec-readers already. Seven files conflict; chrome.rs, LEDGER.md and QUEUE.md merge by themselves (still: every row of both).

| File | Take |
|---|---|
| handlers/aether/src/net/pageaddr.rs | this branch's file whole |
| handlers/aether/tests/elf_chrome/stand.rs | both sides of both hunks: `NO_PLACE`, `NO_SOCKET`, `LOOKS`, and `READ`, `FILES`; `network` clears all of them |
| handlers/aether/tests/elf_chrome/wiring.rs | all of this branch's tests. exec-join's `a_page_of_the_web_holds_no_file` goes from `image_inputs` and `favicon` to `parts::begin`, and keeps its check that no file of the volume was read |
| user-aether/src/main.rs | this branch's side of every hunk. Outside the markers exec-join's `stack_bytes`, its check in `_start` and the test hook in `read_volume` are there already: keep them |
| user-aether/src/net.rs | this branch's side (`pub use fetchseq::Asker`) |
| user-aether/src/style.rs | both: exec-join's `const MAX_BOX_DEPTH` line, and this branch's `img_intrinsic` with `p.size` |
| unaos/scripts/kernelwall.registry | exec-join's rows, then the socket branch's after them, their ceilings counted again: they were added to other bases |

Not marked by git, to be read by hand:
- spool.rs and pdf.rs are this branch's (no `static mut`).
- fetchseq.rs keeps exec-join's `may_name` beside `twin`.
- No layout runs in a worker, whose stack is 256 KiB; the program's own is 1 MiB.
- `resolve` for addresses, `image_inputs`, `favicon`, `subresource`, `fetch`, `static mut IMAGES` and `static mut NET` are nowhere in user-aether.
- The image's root is UnaFS. On a FAT root no long PDF opens, and the page says so.

After it, all of these:
- `grep -rn "resolve(" unaos/crates/user-aether/src` shows the lookup of a name (net.rs), `omnibox::resolve` and the style's weight, and no address.
- `cargo test -p aether --lib -- pageaddr reach` and `--test elf_chrome`: `a_page_of_the_web_reaches_no_file` and `each_caller_asks_its_own_road`.
- The kernel wall's gate is green, then `./arroyo check`, `elf_text`, `test-sockclose` and `test-aether-pages`.
- An answer that sends a page on to `file:` is refused by http_core's redirect rule, which fetchseq.rs asks at each hop.
- No `static mut` in net.rs, spool.rs or style.rs; `net::has_time` is the worker's own.
