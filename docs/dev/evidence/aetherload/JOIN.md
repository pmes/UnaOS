# Merging exec-aetherjoin into the boot tree

For whoever merges exec-aetherjoin with exec-join. Written against exec-join 5cd39ea6f; nothing here was built joined. This tree holds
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

## The conflicts in Aether

| File | Take |
|---|---|
| main.rs | ours for loading (`load`, `arrive`, `frame`, `begin_parts`, `stop`, `cancel`), `follow_link`, `open_given` and `go_to`, which has one argument more: who asks. exec-join's `image_inputs`, `favicon` and `fetch` go. Its `stack_bytes` and the 1 MiB stack stay. No layout may run in a worker: that stack is 256 KiB |
| net.rs | ours; exec-join adds only what is here already |
| chrome.rs | exec-join's field, with `crate::open_given` and `crate::net::given` as above |
| style.rs | our `IMAGES` lock, exec-join's `MAX_BOX_DEPTH` and `NEED_STACK` |
| LEDGER.md, QUEUE.md | every row of both |
| kernelwall.registry | both, counted again |

After it, all of these:
- `grep -rn "resolve(" unaos/crates/user-aether/src` shows the lookup of a name (net.rs), `omnibox::resolve` and the style's weight, and no address.
- `cargo test -p aether --lib -- pageaddr reach` and `--test elf_chrome`: `a_page_of_the_web_reaches_no_file` and `each_caller_asks_its_own_road`.
- An answer that sends a page on to `file:` is refused by http_core's redirect rule, which fetchseq.rs asks at each hop.
- No `static mut` in net.rs, spool.rs or style.rs; `net::has_time` is the worker's own.
