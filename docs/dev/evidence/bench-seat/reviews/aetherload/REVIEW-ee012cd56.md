# Review of a0e53bda7..ee012cd56 (AETHERLOAD), by reading only

Nothing was built or run. All paths are at ee012cd56. `aether/` = `unaos/crates/user-aether/src/`.

## Verdict

- **Push the branch: yes.** No unlocked shared state was found, and the guarded files and the kernel are unchanged.
- **Merge into the tree that boots on real hardware: no, not yet.** L1 and L2 come first, then the QEMU runs at the end.
  Neither is a data race. Both are limits of the real machine (4 sockets in all, 64 MiB a program) that the host test does not have.

## Findings

### L1. HIGH, new. Three workers can use up the machine's four sockets, and keep them
`unaos/crates/kernel/src/smolnet.rs:371` (`NSOCK = 4`, for ALL programs, name lookups included; aarch64 `net_phy.rs:971`, also 4);
`aether/net.rs:141, 469-474` (`SPARE`); `handlers/aether/src/net/fetchseq.rs:184-223, 253`.

- Each worker has its own pool of kept plain-http connections. When it ends, the pool goes into `SPARE` with its sockets open.
- Idle sockets are dropped only inside `Seq::take` (fetchseq.rs:208), that is, at that same pool's next http request. No timer closes them.
  The kernel frees a slot only at SYS_CLOSE, also when the server has hung up.
- **Case:** an `http://` page with three or more pictures on a keep-alive server. The window's pool keeps 1 socket and the workers keep up to 3: 4 of 4.
  Now the person types another address. The lookup needs a slot (`lookup_open` -> `stack_open(usize::MAX)`), gets none, and the page is "Not found" (code -2).
  `address` runs before `take` (fetchseq.rs:253), so the failing navigation does not free even the window's own idle socket. It stays so until the browser
  is closed or an http address whose name needs no lookup is opened. Other programs have no network meanwhile.
- Before, one pool served everything in turn, so one origin kept one socket.
- **Second case, https:** three TLS fetches and one socket of another program: the next lookup or connect fails. `net.rs:528-529` then records the host as `Gone`
  for the page, so all its pictures fail although the host is well. "No socket to be had" is not told apart from a silent host.
- The host test cannot show this: `stand.rs` uses `Conn = ()`, `keep: false` and a new `Seq` for each request.

Cure: a worker closes its parked sockets before `give_back` (or parts are asked with `Connection: close`); the window drops idle ones on a clock; at most 2
workers on the network at once while NSOCK is 4; EMFILE and a lookup refused for want of a slot are tried again, never `Gone`.

### L2. HIGH, new. Each worker loads its own copy of the certificate store; the program can run out of memory and end
`aether/net.rs:121-126, 385-388`; `unaos/libs/sys/vein_ring3/src/trust.rs:77-88`; `lib.rs` `TlsSetup::load`; `heap.rs` (power-of-two classes).

- `Net.tls` is per thread. On the first https picture each worker reads and parses `roots.pem`, `ctlogs.jsn` and `inters.pem`. With the window's there are 4 copies, kept for good.
- `inters.pem` is in the bench tree (`UnaOS-rmbp/system/trust`: 4,679,559 bytes, 2,526 certificates) and the builder stages it when present (`unaos/builder/src/main.rs:56`).
- Counted: the text takes an 8 MiB heap block; the certificates' own bytes take 4.25 MiB in heap classes. Each `Certificate` also copies names, signature, SPKI and key bits:
  about 12 MiB a copy, **by my arithmetic, not measured**. Four copies are about 48 MiB, plus 8 MiB for each load under way, in a 64 MiB window that also holds the image
  (4.7 MiB) and up to 24 MiB of pictures.
- The file read is refusable. The parsing (`to_vec`, `push`) is not: a failed allocation there is a panic, and all tabs go.
- **Case:** the first https page with three https pictures, on a stick with `inters.pem`.
- The load also counts against the page's 20 s and does not look at cancel.

Cure: one store, loaded once and then only read, shared by reference; each worker keeps only its own `CryptoProvider` (it has a `RefCell` and must not be shared).

### L3. MEDIUM. Cancel does not interrupt a system call; it waits up to about 2 s
`aether/net.rs:161`; `vein_ring3/src/net.rs` (`tick` is asked between calls); smolnet.rs `RECV_MS`, `CONNECT_MS` 2,000 ms, `RESEND_MS` 1,000 x 2.

- One `SYS_SOCK_RECV` or `SYS_CONNECT` sleeps in the kernel up to 2 s, a lookup up to 2 s. The host stand-in asks the hook every 1 ms, so it says nothing of this.
- **Navigation, Esc, tab close:** the window does not wait. `tend` joins only a worker already `Leaving` (parts.rs:272-277). But the old workers hold their thread
  and socket up to about 2 s more, so the new page's pictures start late and L1 is nearer.
- **Program end by Esc:** nothing is joined. x86 frees the window with the last task, so it can stay on the glass, dead, about 2 s, or longer while a worker loads
  certificates, unpacks or decodes, which have no time bound. aarch64 arms a kill for the siblings.
- **The close box (x86):** the windows close first and the process is killed (`wc_close_click`): no wait seen.
- So neither the 4 s connect nor a 29 s read can hang the window.

### L4. MEDIUM. A worker's stack has no guard
`aether/thread.rs:109, 158-177`. The stack is 256 KiB of ordinary heap. The TLS certificate check, Brotli and the image decoders run on it. An overflow writes silently
over the neighbouring heap block. The deepest use is not measured. user-stria has the same shape, but runs no TLS on it.
Cure: a pattern at the low end, checked at join and said on the wire; measure it in QEMU.

### L5. MEDIUM. The picture budget counts pixels, not what the heap takes
`aether/parts.rs:38-44, 385-428`. A 9 MiB picture takes a 16 MiB heap block, so 24 MiB can cost up to 48. A decoder's working memory is outside the budget (a JPEG's
coefficients, up to 16 MiB). Some decoder allocations cannot be refused (`pixel_core/src/webp.rs:720, 880`) and end the program. `forget` clears the books while an old page's
decode still runs. The old road had no budget, so this is better than before. Cure: charge the rounded size plus the working memory.

### L6. MEDIUM, older (F62), now threefold
`aether/net.rs:547`. gzip and br still unpack without limit, now up to three at once, and cancel is not asked while they do. The queue notes it (exec-docsize).
It should land with or before this.

### L7. LOW-MEDIUM. `unsafe impl<T> Sync for Lock<T>` has no `T: Send`
`aether/thread.rs:57`. The compiler no longer objects if someone puts an `Rc` in a shared `Lock`. `TlsSetup` (a `Box<dyn CryptoProvider>` with a `RefCell`) does move between threads
through `SPARE`; by reading it is owned whole, so today it is sound. Cure: `T: Send`, and one named wrapper with its reason for `TlsSetup`.

### L8. LOW. The heap's lock spins without sleeping
`vein_ring3/src/heap.rs:125-127`. If a worker is preempted while holding it, the window spins for the rest of its slice. The lock is also held across SYS_SBRK, which maps every page
of an 8 MiB block. Short stalls, not a hang: ring-3 threads have one priority.

### L9. LOW. A typed `http://` address that redirects to its own `https://` loses `Strict` cookies
`fetchseq.rs:303-314`; the test expects it. The person looks logged out until they click a link on the site. A scheme-less address gets `https` first, so it is rare.

## Shared state touched from a worker

| State | Where | Guard |
|---|---|---|
| Heap | main.rs:117, vein_ring3 heap.rs | spin flag; SYS_SBRK inside it, and the kernel's own lock |
| `ROAD` (queue, results, hosts, time, bytes) | parts.rs:177 | `Lock` |
| `DECODING` | parts.rs:181 | `Lock`, workers only, held across a decode |
| `JAR` (cookies) | net.rs:139 | `Lock`, for reading (370) and for storing (424) |
| `SPARE` (TLS setups, DNS caches, pools) | net.rs:141 | `Lock` for the move; one owner in use |
| TLS setup, DNS cache, connection pool | net.rs:121 | not shared: one per thread (cause of L1, L2) |
| TLS session cache | none is used | - |
| `ENDS`, `ENDED`, `LOW` | net.rs:144, thread.rs | atomics |
| `TICK` (wait hook), `ALLOC_FAILED` | vein_ring3 net.rs, heap.rs | atomics; every thread stores the same hook. `ALLOC_FAILED` can be cleared by another thread, so only the exit code may be wrong |
| Socket handles | kernel, by program, not by thread | the kernel's table and `STACK` lock |
| Console lines | one SYS_WRITE a line | - |

Window's thread only: `NET`, `CTYPE`, `THREADS`, `IMAGES`, the `static mut` of theme.rs and of vein_ring3 `bus.rs` and `holocron.rs`.
**I found nothing shared without a guard.** user-stria's worker reads files and decodes; it does no network, so sockets and TLS from a second thread are new with this change.

## The other questions

- **Hand-back:** results lie in `Rec.done` under a page number used once (main.rs:248). `take` holds `ROAD` for a `mem::take`; layout is outside it, once a batch, every 250 ms at most.
  Back or Forward to the same address and a reload each make a new number. A parked tab takes by its own page (chrome.rs:758). No script runs, so no node is removed.
  By reading, an old result cannot reach another page or tab.
- **The 20 s:** waits side by side count once, not summed. It covers lookup, connect, TLS, body, unpacking and the certificate load, and can be overrun by a call of about 2 s.
  Pictures not loaded are shown as failed (alt text). A reload starts it again.
- **Queue:** 30 pictures and an icon a page, so 10,000 pictures cost nothing more.
- **Security rules, old road against new:** https-only at the first address and at each hop (net.rs:480-490, 438-449), cookie context, redirect count, coded size: each still applied to every
  picture and to the icon. No skipped check found. The not-secure mark is not touched.
- **F61** closed by design, for pictures; the document's own fetch still blocks up to 30 s (ELFPAGELOAD). **F62** open. **F63** closed, fetchseq.rs:233-242. **F64** closed, fetchseq.rs:314.
  **F65** closed, main.rs:661, chrome.rs:677, 858. **F66** closed: net.rs:427; net.rs:526-530 (but see L1); chrome.rs `save_page`.
- **Unsafe, new:** `Sync for Lock` (thread.rs:57) and its two dereferences (84, 90), with reasons; the x86 entry in assembly. No hand-written `Send`. Two `static mut` uses in style.rs are gone.
- **Panic in a worker** ends the whole program: the worker leaves its code and goes, and the window's thread exits at its next turn (thread.rs:29-44, main.rs:1135). If that
  thread is fetching a document, its wait hook sees `ended()` and stops after the system call it is in, about 2 s at most.
- **Guarded files and the kernel:** none in the delta (`git diff --name-only`). The x86 kernel keeps each thread's FPU state and joins by a semaphore (sched.rs `Task::fpu`, `exit`).

## To be RUN in QEMU, by a builder, before anyone trusts the threads

1. x86 and aarch64: an https page with 30 pictures over real TLS, `inters.pem` staged. Print peak heap, SYS_SBRK refusals, and the four TLS loads and their time (L2).
2. A keep-alive `http://` server, a page with 6 pictures; then at once, and after 60 s, a page of a new host; then a lookup from another program. Print the sockets in use (L1).
3. A server that accepts and says nothing: Esc, navigation, tab close, the close box, Esc to end. Time each, and the time until the window and the threads are gone (L3).
4. 200 loads and reloads across 3 tabs, on 1 core and on 4: threads spawned = joined, no row left, memory level.
5. Stack fill pattern: the deepest use over TLS 1.2 and 1.3, br, and progressive JPEG, WebP and PNG (L4).
6. A forced panic in a worker, and one while it holds `ROAD`: the program ends and the next start works.
7. aarch64 with its 8 threads taken: pictures fail, and the window lives.

## Not read

The insides of tls_core, crypto_core, the inflater, Brotli and the decoders beyond the lines cited (searched for global state only); `wholefile_core`; layout_core; the aarch64 scheduler and
socket code beyond the limits and the thread calls; the kernel's file path under several readers; the older tests in `wiring.rs`; LAWS.md. The 12 MiB a copy in L2 is an estimate.
