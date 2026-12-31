SR9860 l2-tpdrag design (base 6dd74a67a, worktree /home/pmes/src/github.com/pmes/exec/l2-tpdrag)

RED 1 TPDRAG
- Fixture: unaos/crates/kernel/src/drivers/ehci/mod.rs tpdrag_selftest (~L18890). Its `want` (L18915) is
  tp_scale(-60), tp_scale(-30), tp_scale(30), tp_scale(30) per axis.
- Code under test: TpCensus::mt_step (L17089). Since f606caec4 (FINEMOTION B496, Peter at the glass flight 27:
  fine motion dead) and POINTERSCALE B540 / POINTERSCALE2 B554 / TRACKPADMT B818, the delta is
  finemotion::step2((rx,ry), &mut self.mt_res) (L17130): vector-magnitude curve in Q8 with a CARRIED remainder.
  tp_scale is only the old per-axis divide; mt_step does not call it. Capture g3 line 436/437:
  `TPSCALE ... -> PASS`, `TPDRAG: decoded=true mover_seq=0110 buttons=0111 d1=-21/0 d3=6/0 -> FAIL`.
  The mover and button legs match; only the deltas differ. Verdict: code intended (ledgered, Peter-driven), the
  oracle is stale.
- Change: `want` computed through the SAME fn, finemotion::step2, with one carried remainder r across the four
  frames, as mt_step carries self.mt_res (frame 0 is the 1->2 contact step: mt_res reset and prev=None, so no
  motion and r=(0,0); frames 1..3 are no-jump steps: gap ~0 ms, magnitudes 60/42/30 << MAX_STEP 976, and the
  mover change 1->0 at frame 3 does NOT reset mt_res). Raw steps: (0,0), (-60,0), (-30,+30) (y negated),
  (+30,0). step2 on (0,0) returns (0,0) and leaves r unchanged, so one uniform from_fn over the four rows.
  This is the shape the sibling decoder fixture already uses at mod.rs L17365. tp_scale stays (TPSCALE's own
  fixture uses it). Comment updated. GO-RED unchanged (hard-code mover=0).

RED 2 G3-ORDER (the registry holds fixtures that read the root)
- Cause: tests.rs `register` under tests-at-boot calls f() at once (L65-70). ensure_shellux's first call ran at
  ~5 s (g3 serial 1424), the root pass bound at serial 1681 / 1785 (`root-pass BOUND ... at=9701ms`). Measured
  pre-bind registry fixtures that read the root mount table (all at g3 serial 1450-1455, all from
  ensure_attr/ensure_volumes, tests.rs L237/L491):
    attr        (fs/attrsys.rs:291, list_attrs on /home or /)            -> SKIP reason=no-unafs-volume
    volumes     (fs/volumes.rs:169, volume_name("/"))                     -> SKIP reason=fat-root
    testf       (fs/volumes.rs:222, stat /system/test-f)                  -> FAIL reason=no-dir
    rootdisk    (fs/rootdisk.rs:141, volume_name("/"))                    -> SKIP reason=fat-root
    bootfat     (fs/bootfat.rs:99, sacred(): the UnaFS-root seal)         -> SKIP reason=fat-root
    bootfatseam (fs/bootfat.rs:274, same)                                 -> SKIP reason=fat-root
  Not held: unplug (removable volumes, reason is the UNAOS_USB2 knob), and every other pre-bind verdict in
  1424-1485 (VERDICTS INSTALLBARE LOGINFURN FLIGHTRING HELPVERB DMA POINTERFEEL ECQNAMES AMLONE PREEMPTOFF
  BRIGHT*) reads no volume. The SETTINGS line at 1443 is the window-open witness, not the registry fixture.
- Mechanism, ONE place, tests.rs tail:
    static ROOT_HELD: Mutex<Vec<(&'static str, fn())>>
    pub fn register_root(name, f): under all(tests-at-boot, x86_64): if !fs::bootdisk::root_pass_open("tests-root")
      (outside the lock, prints the one `[vfs] root-pass HOLD probe=tests-root` line), then take ROOT_HELD and
      re-ask root_pass_open (dedup'd, prints nothing) under the lock; still closed -> push (dedup by name), drop,
      print `[tests] hold <name> :: ROOTHOLD (SR9860): the fixture reads the root volume and runs on the root
      pass's verdict ::`, return. Otherwise (open, or any other cfg) -> register(name, f) exactly as now
      (default builds: deferred to the verb, unchanged).
    #[cfg(tests-at-boot)] pub fn root_release(verdict: &str): take ROOT_HELD under its lock; empty -> return;
      print `[tests] release n=<n> verdict=<bound|none> at=<ms>ms held=<names> :: ROOTHOLD ...`, then for each
      AT_BOOT += 1 and f() (outside the lock). Each fixture then prints its own verdict line as before.
  Release site: fs/bootdisk.rs root_pass_service, at its two verdict points, right after the BOUND println
  (before `return;`) and after the NONE println: `#[cfg(feature = "tests-at-boot")] crate::tests::root_release(..)`,
  line-neutral (appended on existing lines, code first). root_pass_service is the root step every x86 service loop
  (main.rs 1245, 1730, 6002) calls, so all three loops release with no main.rs edit. Race: the verdict store
  (Release) precedes root_release's lock; register_root's decisive check is under the same lock, so a fixture
  is either pushed before the take or sees the pass open and runs at once; none is lost.
  aarch64: root_pass_service is x86-only, so register_root registers at once there (as aether's boot_held does).
- Registrations switched register -> register_root for the six names (same lines, tests.rs L237 and L491; the measurer corrected L379 to L237).
- Not touched: aether's own hold (aether.rs boot_held, main.rs:6002 call, SR9781 on exec-l3-sticky). Fold note:
  once both land, aether::ensure becomes register_root("aether", selftest) and boot_held plus the main.rs call go;
  no textual overlap (this branch does not edit main.rs).
- Expected wire on gate 3: `[vfs] root-pass HOLD probe=tests-root` and six `[tests] hold` lines near 1450, the
  BOUND line naming held=witness-fixture,tests-root, then `[tests] release n=6 verdict=bound`, then the six
  verdicts after it; TESTF should then read the builder-staged /system/test-f.
