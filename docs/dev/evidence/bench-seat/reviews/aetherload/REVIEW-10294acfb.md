# Review of ee012cd56..10294acfb (AETHERLOAD rounds 2 and 3), by reading only

Nothing was built or run. Paths are at 10294acfb. `aether/` = `unaos/crates/user-aether/src/`. Findings continue from L9.
What the QEMU run showed is the builder's record (`docs/dev/evidence/aetherload/runs.txt`), not mine.

## Verdict

- **Push the branch: yes.** The heap lock is sound by reading, the guarded files and the kernel are unchanged, and the lane's guest is closed.
- **Merge into the tree that boots on real hardware: only after** the kernel closes sockets (SOCKCLOSE), and with L10 cured.
  Before that merge, one run of TLS in a worker and one start on aarch64 are also owed: neither has happened in ring 3.

## Findings

### L10. MEDIUM, new. The address field can show the old page's address over the new page
`aether/chrome.rs:650-670` (`loaded` sets `ch.url` and leaves `ch.omni`), `497-502` (`focus_omni` copies the old address), `2149` (a focused field paints its own text); `aether/main.rs:1098-1106`.

- Before, a load held the window, so no page could arrive while the field had the keys. Now it can.
- **Case:** on `https://mail.example` the person follows a link to a slow `https://evil.example`, then presses Ctrl+L. The field shows `https://mail.example`, selected.
  The new page arrives. The field still shows `https://mail.example` over evil's content until it loses the keys. Evil is `https`, so no mark appears.
  The only signs are the tab's title, which evil chooses, and the status line, which shows the new address for a while.
- Cure: in `loaded`, if the field's text is still what it was opened with (`saved`), open it again with the new address. Keep only what the person typed. Add a test.

### L11. MEDIUM while SOCKCLOSE is open. Asking "is a socket free" uses one up
`aether/sockets.rs:137-143` (`none_free`), called from `aether/net.rs:366` on each lookup that answers -ENOENT; x86_64 `syscall.rs:10073-10081`, aarch64 `syscall.rs:9568-9576` (`SYS_CLOSE` answers -EINVAL for a socket and leaves it).

- **Case:** four mistyped names. Each lookup fails, each probe opens a socket the kernel does not take back, and no program has a network until Aether ends.
- The program's own count does not see the probe: the wire can say `sockets used=0` with all four gone.
- The kernel's cure ends it. Better in the end: the resolver answers -EMFILE itself, and the probe goes.

### L12. LOW-MEDIUM. The sentence for "no socket" is wrong today
`aether/main.rs:607-615`. On the fifth connection the program waits 5 s (`sockets.rs:25`) and then shows, in place of the old page:
"No connection is free. The page ... was not loaded: other pages and programs are using all the network connections there are. Try again in a moment."
Today the browser itself holds them, and trying again never helps; only closing the browser does. True once SOCKCLOSE is cured.
Each https fetch is one connection (`net.rs:447`), so one https page with three pictures uses all four. The old code closed with the same call, so this limit is not new.

### L13. LOW-MEDIUM. The store's memory is counted short
`aether/net.rs:160-171`, `parts.rs:46-50, 502-507`; `heap.rs` (a freed block serves only its own class).

- `TRUST_BYTES` is what stays live, about 16 MiB. The text of `inters.pem` (4.7 MB) also took an 8 MiB block, which is freed but serves only 8 MiB requests afterwards.
- By my arithmetic, not measured: image 4.7 + store 24 + pictures and decoder up to 28 = about 57 of 64 MiB, before the canvas, the bodies, three stacks and the documents.
- **Case:** three tabs full of pictures and a 4 MiB page: an allocation that cannot be refused fails, and all tabs go. Every start now pays this, also for a page of the volume.
- Cure: count what the heap grew by, not what is live; print the peak in the lane.

### L14. LOW. A store that cannot be read at the start stays unread
`aether/net.rs:162-177`, `main.rs:1243`. The first answer is kept until the program ends. That rule is older, but the read has moved from the first https page to the program's start,
so one busy volume at start means no https for the whole run. It fails closed. Cure: keep only a success, or -ENOENT.

### L15. LOW. Back pressed twice during a load goes back one page
`aether/chrome.rs:673-680`. The step is undone until its page is there, so the second press asks for the same entry again. The history itself stays right.

### L16. LOW. Two silent pages in other tabs hold both sockets
`aether/sockets.rs:67-101`, `parts.rs:522-532`. Pages do not make way for pages. A third tab's page waits up to 30 s and then says "No connection is free".

### L17. LOW. The lane's switches can be stepped past by a set variable
`unaos/arroyo:10871-10877`. The refusals and `UNAOS_TESTF=0` stand inside `if [ -z "$UNAOS_AETHER_PAGES" ]`. With `UNAOS_AETHER_PAGES=1` already in the environment both are skipped, and the builder's
20-file download is possible again. The guest stays closed: `UNAOS_NET=isolated` is set on the builder's own line (10887), and an added `UNAOS_USBNET` netdev is refused before the first instruction.
Cure: set `UNAOS_TESTF=0` on the builder's line too, and use an inner name of its own for the second entry.

### L18. LOW. `sockets at one time, program most=2` is a sample
`aether/sockets.rs:116-125` writes the count once a frame, and it counts permits, not kernel sockets (L11). The bound comes from the code (`permit`), not from that line.

### L19. LOW, older. The rule "no test reaches another machine without `UNAOS_TEST_FETCH=1`" has no enforcer
At this commit the name stands only in `docs/dev/QUEUE.md`; no script or builder reads it. The verbs are listed below.

## 1. heap.rs (`unaos/libs/sys/vein_ring3/src/heap.rs:124-139`)

- **Exclusion:** intact. The only change is in the branch where the exchange failed, so the sleeper does not hold the lock. After the sleep the loop does the same exchange again (Acquire). The release is unchanged (Release).
- **Lost wake-up:** none possible. Nothing is waited for but time.
- **Re-entrancy:** none. `sleep_ms` is one system call with numbers only (`sys.rs`): no allocation, no lock in ring 3. The kernel's sleep uses the kernel's own lists.
- **One thread:** the first exchange succeeds, so the sleep is not reached. (aarch64's weak exchange may fail for no reason; 256 times running is not a real case, and the cost would be one tick.)
- **Who has two threads:** of the programs with this heap only aether and stria call SYS_THREAD_SPAWN. `vug` does too, but it has no heap; `vug-cad` has the heap and no thread.
- **Sound in STRIA.ELF:** there is no sound thread. The window's thread decodes and feeds the sound (`user-stria/src/main.rs` `feed_audio`), and the picture worker shares the heap. That thread already sleeps 1 to 10 ms
  each pass, so the kernel's ring must cover more than one such sleep. A sleep needs a holder that was preempted or is inside SYS_SBRK; spinning would have waited there too. I see no new click by reading. Not measured.
- **The time:** x86_64 one tick, about 1 ms. aarch64 rounds up to its 250 Hz tick, so up to 4 ms; without a timer it yields (aarch64 `syscall.rs:7589-7607`).
- **Callbacks:** ring 3 has no signals, so the allocator is not entered from one.
- **Left as before:** a panic inside the closure would leave the lock held, and this loop does not ask whether the program has ended (`thread.rs` `Lock` does). No panic was found on that road.

## 2. The lane's isolation

- **`restrict=on`:** always, in the builder's one string (`builder/src/main.rs:2455-2461`). No fallback: without `UNAOS_NET_FWD` it stops.
- **Second look:** QEMU starts with `-S`. `aether-pages.py` `drive` reads the running QEMU's own arguments and refuses (exit 3, QEMU ended) if there is no netdev, a second open one, `-nic`, `-net`, `hostfwd`, `smb`, or another forward command.
- **Order of the test:** this host's own port is tried first, and 1.1.1.1 only if that was refused.
- **`cmd:`** has the python path, the script's path and a port number. No environment value enters it. A path with a blank or a comma is refused.
- **The server** binds 127.0.0.1 on a free port. Pages are made in memory. A file is served only by exact name from `--file`, so `..` leads nowhere. The relay connects to 127.0.0.1 only.
- **The download:** `stage_testf` (`builder/src/main.rs:308-353`) runs `curl` for each pinned row missing from `target/testf-cache`. It is called at 1631 and 1755. No switch asked for it.
  `UNAOS_TESTF=0` returns at its first line, so it closes both calls (but see L17).
- **The rest of the lane:** it does not enter the font, firmware or SELFBUILD fetches. `cargo` runs without `--offline`, so a missing crate would be fetched. "This lane fetches nothing" holds with a full cargo cache.
- **Other verbs with the same fetch and no switch:** every one that runs the builder: `x86`, `test`, `test-fat`, `test-selfhost`, `test-install`, `test-ptr`, `test-splash`, `test-zenbook`, `twoboot`, `esp-x86` (and `esp-zenbook`), `vm-image`.
  Beside it: `esp-x86` and `vm-image` fetch fonts; verbs that build `vug` fetch the SELFBUILD sources and toolchains when absent, except where stubbed (`twoboot`, `test-zenbook`); `kernel8` fetches firmware. The x86 test guests are on an open network.

## 3. The builder

One new branch, taken only for `UNAOS_NET=isolated`. Every other value goes where it went. No image of another verb changes.
The lane leaves an AETHER-X86.ELF with the planted panic in `target/`; the verbs that stage it build it again first, but a bare `cargo run` in `builder/` would not.

## 4. L1 to L9

| | State | Where |
|---|---|---|
| L1 | Closed in the program; its effect waits for SOCKCLOSE | One count (`sockets.rs:36-101`). `Permit` gives back on drop, and each error path drops it (`net.rs:413-425`). Parked ones close first |
| L2 | Partly | One store (`net.rs:149-179`); the count is short (L13) |
| L3 | Partly | The window closes at once (`sys.rs:78-88`). A worker still stays up to about 2 s in a call; the builder saw 6.3 s for one end |
| L4 | Partly | Pattern read at the join (`thread.rs:186-199`): it tells afterwards. Not measured under TLS, br, JPEG or WebP |
| L5 | Partly | Rounded size and an estimate for the decoder (`parts.rs:449-507`). WebP allocations that cannot be refused remain |
| L6 | Open | `net.rs:644`; queued with exec-docsize |
| L7 | Closed | `thread.rs:57` |
| L8 | Closed | `heap.rs:124-134` |
| L9 | Closed | `fetchseq.rs:270-273, 365-367`: only the same host, path and query, first hop, typed |

## 5. The page off the window

- **Whose page:** each load has a number used once. `cancel` forgets it, so a late answer finds no record. A parked tab keeps its own number.
- **At commit:** address, content, mark, title and history change in one call (`arrive`, main.rs:591-665). The address is the last hop's. A failed load shows the asked address over the browser's own text, unmarked.
- **While loading:** address and mark are the old page's, and so is the content. The new address is only in the status line. That is the right way round: a slow link cannot put another address over a page. The one hole is L10.
- **Redirects:** followed in the worker; nothing of a middle hop is shown.
- **Back during a load:** the load is given up and the step is made on arrival (L15).
- **A press** held down keeps the page from changing under it.

## 6. A worker's panic

The person sees the window vanish with all its tabs, and no word. The exit code (3) is only on the serial wire. The old code also ended on a decoder's panic, so this is no step back.
Acceptable for the merge as a known gap (QUEUE AETHERPANIC). A page can cause it on purpose if a decoder can panic, so the notice should come soon.

## 7. Guarded files and `unsafe`

- a0e53bda7..10294acfb touches none of player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs, nor `unaos/crates/kernel` (`git diff --name-only`).
- New `unsafe` in this delta: two views of a worker's stack block (thread.rs, the fill and `measure`). The first is before the thread exists, the second after its join. `Sync for Lock` now asks for `T: Send`.

## Not read

libslirp and QEMU (what `restrict=on` does is from general knowledge, and the builder's run agrees); the decoders, tls_core, http_core and crypto_core; the kernel's audio ring size; aarch64's scheduler beyond the sleep call;
the new host tests beyond their names; `qmp_type.py`, `typist.sh`; the hands of the lane's first runs; arroyo outside the verbs and fetches named; LAWS.md.
