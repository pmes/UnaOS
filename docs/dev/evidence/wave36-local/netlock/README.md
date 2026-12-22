# NETDEVLOCK (LEDGER SR10339) and ALERTRETRY (LEDGER SR10450)

Branch `exec-netlock`, from `exec-kernelhangs` at 0c22c655d. The first half is the first round (tip a7b30dceb); its line
numbers are of that tip. "After the review" is the second round.

## The hang, as it was seen

Lane o1 of `exec-kernelhangs` (9e7b973e7), last lock lines:

```
[lock] held-too-long name=smolnet.rs:480 at=smolnet.rs:694 by=248@cpu3 ms=674921 waiters=3
[lock] spin-wait name=smolnet.rs:480 at=smolnet.rs:1123 waiter=258@cpu2 on=248@cpu3 ms=674611
[lock] spin-wait name=smolnet.rs:480 at=smolnet.rs:933 waiter=264@cpu3 on=248@cpu3 ms=674897
[lock] spin-wait name=smolnet.rs:480 at=smolnet.rs:2484 waiter=16@cpu5 on=248@cpu3 ms=626049
```

`smolnet.rs:480` is `STACK`. Task 248 is a restarted `usb-pump`. It held `STACK` in `pump_until` (:694) and was switched
out. Task 264, on the same core, was a dying program: `free_row_sockets` (:933) spun for `STACK` with interrupts masked.
`NET_DEVICE` (`drivers/e1000.rs`, `rx_ready`) has the same shape and was the first report.

## Every lock on the network path

"Shape" = taken by a task that can be switched out while it holds the lock, and by a waiter that cannot yield (a system call
or a teardown: interrupts masked). Lines are the lines of this branch; K = `unaos/crates/kernel/src`.

| lock | shape before | now |
|---|---|---|
| `NET_DEVICE` K/drivers/e1000.rs:1068 | yes: `usb-pump`, `net_tick`, shell verbs / every socket call | masked, one descriptor at a time. The protocol engine left it |
| `ENGINE` K/drivers/e1000.rs:1072 | new lock | no waiter spins: `service_net` (:1204) tries, the verbs sleep between tries (`engine`, :1075); no system call waits for it |
| `STACK` K/smolnet.rs:480 | yes: `pump_until`, `net_tick` / socket calls, `free_row_sockets` | a hold is one poll, so not masked. `StackLock` (:488): `lock` tries and sleeps. Teardown (:1018) marks `ROWS_GONE` (:520) and tries once |
| `STATION` K/wifi/bringup/join.rs:307 | yes: the station's service / the stack's poll | the stack's side tries (:337, :357, :368, :382, :395) |
| `REJOIN` K/wifi/bringup/join.rs:520 | yes: the station task / `lose`, under a system call's poll | masked, a few stores |
| `MAC` K/drivers/mt7925.rs:1160 | yes | masked, a copy |
| `S9_LINK` K/drivers/mt7925.rs:2441 | yes: join, watch, EAPOL / the stack's poll | the stack's side tries (:2682, :2717, :2740, :2745, :2754) |
| `S10_EAPOL` K/drivers/mt7925.rs:2998 | yes: the station task / `link_rx` | masked, one move; the copy is made before |
| `UD_CLIENT` K/drivers/xhci/usbnet.rs:2120 | no: every take is already masked | unchanged |
| `RXQ`, `TXQ` K/drivers/xhci/usbnet.rs:209, :210 | no: already masked rings | unchanged |
| the xHCI controller's claim K/drivers/xhci/mod.rs | no: a try-claim, nobody waits for it | unchanged; its commands are waited for, see "Left" |
| aarch64 `STACK` K/net_phy.rs:1017 | yes | `StackLock` (:1023), `rest` (:1065), `free_owner` (:1914) marks `OWNERS_GONE` (:1060) |
| aarch64 `NEIGH` K/net_phy.rs:1332 | yes | masked, eight entries |
| aarch64 `VNET_DEVICE` K/arch/aarch64/virtio_net.rs:400 | yes | masked; no wait inside |
| aarch64 `NET4_DEVICE` K/arch/aarch64/rtl8168_tegra.rs:5512 | yes | the socket path tries; a frame met by a busy lock is dropped |
| aarch64 `GENET_DEVICE`, `NET_SERVICE` K/arch/aarch64/genet.rs:1249, :1623 | no: no system call reaches them, only the Pi's own network task, bring-up and `netinfo` | unchanged |

The resolver (K/net_dns.rs) and the time sync hold no lock of their own: they are clients of `STACK`.

The receive: `pump_until` (K/smolnet.rs:736, K/net_phy.rs:1241) tries the lock, polls once, lets it go and sleeps one tick.
It ends at its time limit, or when the program is killed (x86; on aarch64 a killed program is retired when it would next run). After each sleep the lookup asks slot, owner and generation again
(`Sock`, K/smolnet.rs:866, K/net_phy.rs:1077).

## Left

- x86 with a USB network adapter: a receive drives the controller masked (`drive_span`, K/drivers/xhci/usbnet.rs:2821). A
  stalled receive endpoint is reset there (K/drivers/xhci/mod.rs:17287, :17601): up to two commands, each waited for up to
  2 s. Older than this branch (QUEUE USBNETRXRESET).
- `Rtl8168::transmit` (K/arch/aarch64/rtl8168_tegra.rs:2326, the wait at :2389) waits up to 5 ms for its own frame to leave.
  Under a system call that is 5 ms with interrupts masked. It is the caller's own work, not a wait for a lock.
- With no live tick (QEMU raspi4b) or off a task, `rest` spins once instead of sleeping.

## NETLOCK, x86 QEMU

What it does not measure: with the device lock masked, `switched_out=0` and `if_in_hold=0` follow from the mask, so that leg
guards the mask and is not the first report's case. `row_left` is read through the lock, which sweeps first. No real program
dies in it (QUEUE NETLOCKREACH).

Red: the cure taken out while the fixture runs (the device lock not masked; the stack waiter and the teardown spin, with a
250 ms limit so that the boot lives; the lookup does not ask owner and generation). Lane `./arroyo test 900`, native root,
stopped by hand after the verdict:

```
:: NETLOCK: dev_holds=8 dev_asks=3397 switched_out=8 if_in_hold=8 stack_holds=8 stack_waits=8 teardowns=8 row_left=0 stuck=24 gone_ms=2000 -> FAIL ::
```

Clean lane, `./arroyo test 900`, native root, the whole 900 s (rc=1, long-standing FAIL names; the only new name against the
base lanes of `exec-kernelhangs` is NETLOCK):

```
:: NETLOCK: dev_holds=8 dev_asks=4019 switched_out=0 if_in_hold=0 stack_holds=8 stack_waits=8 teardowns=8 row_left=0 stuck=0 gone_ms=2000 -> FAIL ::
:: SOCK-2: ring-3 udp round-trip — socket/bind/sendto OK, recvfrom returned a datagram FROM 10.0.2.3:53, socket teardown clean -> PASS ::
:: SOCK-3: ring-3 tcp round-trip — socket/connect/send OK, recv returned a byte stream FROM 10.0.2.3:53, socket teardown clean -> PASS ::
:: SOCK-4: transferable sockets — grantee received + round-tripped the moved socket, grantor's migrated-away handle -EACCES, gen-rebind rejected, teardown clean -> PASS ::
:: zeolite: DNS sinkhole FAIL — witness=0x0 (list=false fat=false blocked+built=false subdomain=false nearmiss_ok=false fwd_decided=false fwd_relayed=false) cleared=false killed=0 done=0 ::
[task] terminate id=335 name=zeolite-resolver cause=exit freed_kb=0 windows=0
```

The hang legs are green there. The last leg was red, and the fault was in the kernel: `pump_until` asked about its socket only
when a poll was due, so on a quiet wire a closed socket was seen only at the time limit. It now asks after every sleep. No
`[lock]` line of that lane names `smolnet.rs` or `e1000.rs`, and `usb-pump` was restarted twice in it. The resolver ran and
ended; its own verdict is red, as in base lane base0.

Final code (the same source as the two commits of this branch), in the `test-zenbook` lane below:

```
[14:32:44Z] :: NETLOCK: dev_holds=8 dev_asks=2993 switched_out=0 if_in_hold=0 stack_holds=8 stack_waits=7 teardowns=7 row_left=0 stuck=0 gone_ms=22 -> PASS ::
```

## ALERTRETRY, `./arroyo test-zenbook 420`, x86 QEMU, final code

How the lane was driven, because it was not the plain verb:

- The lane's typist does not press Enter on the recovery words, so it waits for ever. The typist was stopped at 311 s and a
  script on the same QMP port pressed Enter, opened the shell from the Dock and typed the lane's own verbs, in order.
- The lane's wall timer was paused meanwhile, so the boot ran longer than 420 s. The verb's own answer is rc=1.
- `tests audiomix` and `tests netlock` were typed as well. Neither is in the lane's list.

Failed starts of the output in the whole boot: 13. Older lanes of this verb on another branch: 15,240 to 46,224; 26,803 in the report.

```
[14:30:56Z] [audio] mix sink=hda did not start: fails=1 next_try_ms=250
[14:30:56Z] [audio] mix sink=hda did not start: fails=2 next_try_ms=500
[14:30:57Z] [audio] mix sink=hda did not start: fails=3 next_try_ms=1000
[14:30:58Z] [audio] mix sink=hda did not start: fails=4 next_try_ms=2000
[14:31:00Z] [audio] mix sink=hda did not start: fails=5 next_try_ms=4000
[14:31:04Z] [audio] mix sink=hda did not start: fails=6 next_try_ms=8000
[14:31:12Z] [audio] mix sink=hda did not start: fails=7 next_try_ms=16000
[14:31:28Z] [audio] mix sink=hda did not start: fails=8 next_try_ms=30000
[14:31:58Z] [audio] mix sink=hda did not start: fails=9 next_try_ms=30000
[14:32:28Z] [audio] mix sink=hda did not start: fails=10 next_try_ms=30000
[14:32:58Z] [audio] mix sink=hda did not start: fails=11 next_try_ms=30000
[14:33:28Z] [audio] mix sink=hda did not start: fails=12 next_try_ms=30000
[14:33:58Z] [audio] mix sink=hda did not start: fails=13 next_try_ms=30000
```

The typed verbs, each on its verdict:

```
[zdrive] +5.8s tests platform: saw ':: PLATFORM: '
[zdrive] +10.9s tests ec: saw ':: EC: '
[zdrive] +16.2s tests nvme: saw ':: NVME: '
[zdrive] +22.7s tests i8042: saw ':: I8042: '
[zdrive] +28.1s tests dwi2c: saw ':: DWI2C: '
[zdrive] +34.0s tests hdacensus: saw ':: HDACENSUS: '
[zdrive] +39.7s tests gopshot: saw ':: GOPSHOT: '
[zdrive] +45.2s tests eclid: saw ':: ECLID: '
[zdrive] +50.9s tests suspend: saw ':: SUSPEND: '
[zdrive] +56.7s tests ecqnames: saw ':: ECQNAMES: '
[zdrive] +62.6s tests dwi2cacpi: saw ':: DWI2CFAST: '
[zdrive] +67.9s tests wpa2: saw ':: WPA2KAT: '
[zdrive] +73.9s tests wifileave: saw ':: WIFILEAVE: '
[zdrive] +79.6s tests unafs: saw ':: UNAFSX86-T: '
[zdrive] +85.4s tests audiomix: saw ':: AUDIOMIX: '
[zdrive] +91.6s tests netlock: saw ':: NETLOCK: '
[zdrive] +100.1s tests bootlist: saw ':: BOOTLIST: probe'
```

`tests audiomix` was red in that round because its expectation could not be met; see below.

## Type-checks, first round

plain x86, desktop, witness, Pi, virt, Orin: rc=0. Also virt with virtio-net, Orin with its network, and x86 with Wi-Fi: rc=0.

## Not run, first round

- aarch64: type-checked only. No aarch64 boot, no fixture there.
- Wi-Fi (`mt7925.rs`, `join.rs`): type-checked only.
- A program killed inside a receive: read, not run. The teardown leg ends a row by hand.
- The whole `./arroyo test 900` lane on the final code: it ran before the last change to `pump_until`.
- The sign-in that said "Could not finish - try again": not reproduced. The lane's sign-in went through.
- A sound output that comes back after a failure. Metal.

# After the review (REVIEW-a7b30dceb)

## 1. State held across the stack lock's sleep

A task can be killed where it sleeps. Every socket call was read for state it would leave behind.

| call | held across the sleep | now |
|---|---|---|
| x86 `sys_recv`, a socket handed over | the inbox slot, RESERVING, which teardown skips | the slot is given back first |
| x86 DHCP pumper | a "running" flag: a killed pumper stopped later leases | a deadline |
| both: a killed task's network scope | the scope row | given back when the task is reaped |
| socket, bind, listen, accept, connect, send, sendto, recv, recvfrom | nothing | unchanged |
| aarch64 `SYS_RECV` | moves no socket | unchanged |

No run kills a program there.

## 2, 3. Sound: `./arroyo test-zenbook 420`, unattended

rc=1. The typist pressed Enter on the recovery words and the boot list ran `tests audiomix`:

```
[15:15:45Z] [audio] mix test zc_440=879 zc_660=1319 zc_mix=1319 peak_440=8192 peak_mix=15643 peak_gain_half=4096 peak_master8=4096 exact=1
[15:15:45Z] :: AUDIOMIX: sources=2 mixed=ok underruns=0 mute=ok retry=ok -> PASS ::
[15:15:45Z] :: BOOTLIST: ran=2 pass=2 fail=0 skip=0 heavy=none ms=101 ::
```

FAIL lines of that lane:

```
[15:15:29Z] :: S5DRAIN: FAIL — filled=64 lines=65 bytes=4332 want_bytes=4288 residue=5 dropped=0 ::
[15:15:30Z] :: USBSTOR: boot_medium_kept=0 stick_at_boot=1 pw_write=none mounted=- hotplug=- -> FAIL :: reason=unmountable-disk refused=1 ::
[15:16:28Z] :: INPUTSTALL: key_queue_max_ms=3 comp_max_ms=278 hid_gap_max_ms=25 strand_pct=0 bound=50 -> FAIL :: events=34 frames=0 strands=0 strand_bound_pct=1 span=60s
```

The typed half stopped, for want of a shell to type into (QUEUE ZENTYPISTSHELL):

```
[typist] tests ec: did NOT see ':: EC: ' at +453.0s
```

This lane found a fault in the late-alert rule. The alert of 15:15:49 was not dropped after 1 s; it was let go only at
15:21:21, and until then a new alert would have been refused "busy":

```
[15:15:49Z] [play] alert hz=880+1320 ms=180 bytes=17280 fed=17280 source=1 sink=hda -> started
[15:21:21Z] [audio] source=alert sink=none frames=8640 underruns=0
```

A stream that dies swallows frames, and the accounts count them as played. The rule now also asks whether the output has
worked since its last failure (`OUT_DEAD`, K/audio/mixer.rs). That change came after this lane and was not run in it.

## 4. The network: `./arroyo test 900`, unattended, native root, final code

The desktop knobs of the earlier lanes, and `UNAOS_HDA=1 UNAOS_HDATONE=1`, because without them the lane does not build the
sound code. It ran its whole 900 s. rc=1.

```
:: NETLOCK: dev_holds=8 dev_asks=6190 switched_out=0 if_in_hold=0 stack_holds=8 stack_waits=8 teardowns=8 row_left=0 stuck=0 gone_ms=22 -> PASS ::
:: SOCK-2: ring-3 udp round-trip — socket/bind/sendto OK, recvfrom returned a datagram FROM 10.0.2.3:53, socket teardown clean -> PASS ::
:: SOCK-3: ring-3 tcp round-trip — socket/connect/send OK, recv returned a byte stream FROM 10.0.2.3:53, socket teardown clean -> PASS ::
:: SOCK-4: transferable sockets — grantee received + round-tripped the moved socket, grantor's migrated-away handle -EACCES, gen-rebind rejected, teardown clean -> PASS ::
```

The end of the `[idlenet] window` line: `tx_drop_busy=0 tx_drop_full=0`. Nothing was dropped, so the counters were not seen to count.
No `[lock]` line names `smolnet.rs` or `e1000.rs`.

The late-alert rule, both ways: refused before it opened, and dropped after it opened with nothing played. The next alert played.
No output failed to start in this lane, so the case of a dead output is not in it.

```
[notifypane] sound app=pointerfeel -> requested
[audio] alert dropped reason=stale
[play] alert -> REFUSED reason=stale
[play] alert hz=880+1320 ms=180 bytes=17280 fed=17280 source=7 sink=hda -> started
[audio] alert dropped reason=stale
[audio] source=alert sink=hda frames=0 underruns=0
[play] alert hz=880+1320 ms=180 bytes=17280 fed=17280 source=9 sink=hda -> started
[audio] source=alert sink=hda frames=8640 underruns=0
```

FAIL names not in the base lanes of `exec-kernelhangs` (which had no sound code):

- PLAYER, PUMPHDA, OVERLAYS: also red in lanes of `quarryprincipal` with the sound code (qemu-fin4).
- S5DRAIN, PWRDRAIN: one line more than expected; red in kept lanes of other branches.
- PLAYCODEC, for Opus only: `reason=stalled written=10080 played=0`. The other seven formats passed. Not seen elsewhere.
  Explained by reading in "5. PLAYCODEC, Opus": the pump waited for a DNS answer, not the mixer.
- QUARRYHOVER: `sidebar=FAIL toolbar=FAIL`. Red in two flights of September. Not explained.

`tests zeolite` is red as in the base lanes. `tests audiomix` is not in this lane.

## 5. PLAYCODEC, Opus (by reading that lane's log; the change after it is not run)

Not the mixer. `alert_stale` and `OUT_DEAD` are read in `alert_late` only, and it asks for the name "alert" first; the Player's
source is "player". The log has no `did not start` and no `lost errno` line, so the wait between tries was never in use.

The lines, in order (the last two are cut):

```
7469: [play] open path=/system/test-f/TEST.OPUS format=ogg codec=Opus rate=48000 ch=1 bits=16 frames=None decim=1 out_ch=1 eff_rate=48000 resampled=0 source=player
7498: [audio] arm handle=7 eff_rate=48000 resampled=0 -> ok
7507: [lag] stall at_ms=165878 ... pump=net pump_ms=1003.5
7521: :: SMOLNET: [dns] pool.ntp.org no answer (via 10.0.2.2) — resolver reachable only where the nameserver replies ::
7524: :: PLAYCODEC: fmt=opus path=/system/test-f/TEST.OPUS reason=stalled written=10080 played=0 sink=hda -> FAIL ::
7597: [lag] stall ... pump=net pump_ms=2022.4
```

`tests sock` had armed the SOCK ladder. On an e1000 its DNS rung ran inside `service_net`, on the `usb-pump` loop, and nobody
answered: 2022 ms. The same loop feeds the sound output, so nothing was played, and the fixture calls 2000 ms without a frame
a stall. The other formats did not meet the lookup. The wait is older than this branch (`RECV_MS` = 2 s at 0c22c655d), so the
same meeting can happen there; no base lane shows it, because none ran an Opus play beside an unanswered lookup.

Changed: the DNS rung runs on `net-tick` (`witness_ladder`, K/drivers/e1000.rs), as the clock's lookup does.

The one boot for it gave no answer. `UNAOS_BUSREG=1` was added so that `tests audiomix` would run; it also registers
`tests dwi2ctp`, which panics, so the boot restarted again and again and was stopped by hand. No Opus, AUDIOMIX, NETLOCK or
SOCK line came from it.

```
panicked at crates/kernel/src/drivers/dwi2c.rs:1426:21:
range end index 191 out of range for slice of length 160
```

## 6. Nothing waits on the usb-pump loop (bb0454480), the fake touchpad (e36b47788)

`service_net` waited for a reply in two places. Both now run on `net-tick` (`witness_ladder`, K/drivers/e1000.rs):

- `tests sock`: SOCK-1, 2, 3 and 6, up to seconds each when nobody answers.
- Not a test: the link self-test of every boot with an e1000. Once the gateway answered its ping it opened a TCP connection,
  fetched a stream and sent a datagram, each a spin of up to 8,000,000 polls. In the Zenbook lane above (code before this
  change) it held the loop about two seconds:

```
[15:15:30Z] [selftest] TCP connect to 10.0.2.2:7777 — no server (ok if the backend has none)
[15:15:32Z] [selftest] UDP send to 10.0.2.2:9998 — no echo (ok if the backend has none)
```

A program's own lookup or connect sleeps on the program's task, and the shell's network verbs run on the shell's (read). What is
left on the loop: up to 20 ms for room in a full transmit ring, per frame.

The engine and smoltcp read one receive ring. The engine leaves it alone while a smoltcp wait is on (`smolnet::waiting`).

One boot, `./arroyo test 900`, unattended, native root, `UNAOS_HDA=1 UNAOS_HDATONE=1`, the whole 900 s, on bb0454480. rc=1 on
long-standing FAIL names; none is new against the lane before it (zeolite, missed by the name list, is red with the same line in
base0 and in the lane before). The commit after it changes comments and records only.

```
[tests] sock armed path=net-tick (INPUTSTALL2/R80: the SOCK ladder runs only when typed; its lines follow within a minute)
[net] ladder on=net-tick (INPUTSTALL2: the SOCK witnesses never run inside the usb-pump loop)
:: SOCK-1: smoltcp icmp echo 10.0.2.2 4/4 replies — witness OK ::
:: SOCK-2: smoltcp udp dns query 10.0.2.3:53 -> 64 bytes back — witness OK ::
:: SOCK-3: smoltcp tcp connect 10.0.2.3:53 established, 64 bytes back — witness OK ::
:: SOCK-6: smoltcp tcp listen :8080 armed — awaiting inbound connect (UNAOS_NET=socket injector) — witness PENDING ::
:: SOCK-7: persistent listener :8080 armed — awaiting a SECOND inbound connect (survives accept) — witness PENDING ::
:: SMOLNET: [dns] pool.ntp.org no answer (via 10.0.2.2) — resolver reachable only where the nameserver replies ::
:: NETLOCK: dev_holds=8 dev_asks=7374 switched_out=0 if_in_hold=0 stack_holds=8 stack_waits=8 teardowns=8 row_left=0 stuck=0 gone_ms=20 -> PASS ::
:: SOCK-2: ring-3 udp round-trip — socket/bind/sendto OK, recvfrom returned a datagram FROM 10.0.2.3:53, socket teardown clean -> PASS ::
:: SOCK-3: ring-3 tcp round-trip — socket/connect/send OK, recv returned a byte stream FROM 10.0.2.3:53, socket teardown clean -> PASS ::
:: SOCK-4: transferable sockets — grantee received + round-tripped the moved socket, grantor's migrated-away handle -EACCES, gen-rebind rejected, teardown clean -> PASS ::
```

All eight formats:

```
:: PLAYCODEC: path=/system/test-f/TEST.WEBM format=unknown codec=Vorbis rate=44100 frames=121024 played=121024 done=1 -> PASS :: ch=2 decoded=121024 stated=Some(121024) decim=1 err=None secs=2.7 under=0 sink=hda ::
:: PLAYCODEC: path=/system/test-f/TEST.FLAC format=flac codec=Flac rate=44100 frames=12719 played=12719 done=1 -> PASS :: ch=1 decoded=12719 stated=Some(12719) decim=1 err=None secs=0.2 under=0 sink=hda ::
:: PLAYCODEC: path=/system/test-f/TEST.OPUS format=ogg codec=Opus rate=48000 frames=13844 played=13844 done=1 -> PASS :: ch=1 decoded=13844 stated=None decim=1 err=None secs=0.2 under=0 sink=hda ::
:: PLAYCODEC: path=/system/test-f/TEST.OGG format=ogg codec=Vorbis rate=44100 frames=15435 played=15435 done=1 -> PASS :: ch=1 decoded=15435 stated=None decim=1 err=None secs=0.3 under=0 sink=hda ::
:: PLAYCODEC: path=/system/test-f/TEST.MP3 format=mp3 codec=Mp3 rate=44100 frames=11025 played=11025 done=1 -> PASS :: ch=1 decoded=11025 stated=Some(11025) decim=1 err=None secs=0.2 under=0 sink=hda ::
:: PLAYCODEC: path=/system/test-f/TEST.AAC format=aac-adts codec=Aac rate=44100 frames=14336 played=14336 done=1 -> PASS :: ch=1 decoded=14336 stated=None decim=1 err=None secs=0.3 under=0 sink=hda ::
:: PLAYCODEC: path=/system/test-f/TEST.M4A format=mp4 codec=Aac rate=44100 frames=12701 played=12701 done=1 -> PASS :: ch=1 decoded=12701 stated=Some(12701) decim=1 err=None secs=0.2 under=0 sink=hda ::
:: PLAYCODEC: path=/system/test-f/TEST.AIF format=aiff codec=Pcm rate=44100 frames=45632 played=45632 done=1 -> PASS :: ch=2 decoded=45632 stated=Some(45632) decim=1 err=None secs=1.0 under=0 sink=hda ::
```

`[lag]` lines with a pump step over 200 ms: `u-probes` 129619.7, `desktop-app` 497.4, `root-pass` 1200.3, `prtscr` 213.5. None names
`net`; the lane before had `net` 1003.5 and 2022.4.

In this boot the link self-test ended before its connections (`gateway 10.0.2.2 did not answer ARP — link self-test aborted`), as in
base0, so their new place is not run. See QUEUE SELFTESTARP.

## Type-checks, second round (six)

Plain x86, desktop, x86 with Wi-Fi, Pi: rc=0, before the kernel-wall rework of the resolver and of the alert. Virt with
virtio-net, Orin with its network: rc=0, after it. After those two came the `OUT_DEAD` change (built by the last lane, which
links the sound code) and one field for the USB adapter on aarch64 (K/drivers/xhci/usbnet.rs `NET6_OPS`), which no build has seen.

## Not run

- A program killed inside a receive, a hand-over or a lookup. Two lookups at once. A second DNS question after a lost first one.
- A sound output that comes back; a USB or Bluetooth sound device arriving during a wait.
- `tests audiomix` after the `OUT_DEAD` change, which altered the input of its late-alert step: owed to the Zenbook lane.
- `tests dwi2ctp` with the larger buffer. The link self-test's connections on `net-tick`. SOCK-6 and SOCK-7 with a caller.
- The Wi-Fi set and the build without smoltcp on the final code. aarch64, Wi-Fi and metal: type-checked only.
