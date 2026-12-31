# The volume's lock and who waits for it masked

`fs/unafs.rs` at a413c4288, READ to its end, nothing edited, nothing run. ("Arm" = `attempt_span`, `:6078`.)

1. **What.** One lock, `MOUNT`, for the volume. `with_unafs_attempt` (`:924`) takes it and runs the whole closure inside, the disk included. No queue and no order: whoever sees it free first has it.
2. **Who waits masked.** Every Linux call, as they run masked; also every caller of `with_unafs`, for that masks for each attempt. `with_unafs_read` on AHCI, NVMe or the card only forbids a switch and leaves interrupts as the caller had them, so for a Linux call: masked. On a USB stick reads mask as well.
3. **For how long.** Without a bound. Only the render task has one (1,500 ms, `video/renderwedge.rs:201`). An unmasked waiter gives up its core while a disk is stuck; a masked one spins on.
4. **What a reader holds.** 256 KiB of disk at a time for a Linux read (`native_obj_read`, `fs/vfs.rs:5861`; pieces by `sys.rs:1539`), up to 64 KiB for a mapped page, plus the walk to it. A busy disk ends the attempt, the lock is let go, and it starts again up to 8 times in about 2 s.
5. **What a writer holds.** Only staging and the root's flip: the data goes out with the lock released, under a ticket (`splitwrite`, `:4646`). Who is masked and finds the ticket taken is told Busy at once. The whole commit is in the hold on a ciphered volume, when a stage was lost, and in the move to v7.
6. **Most today on one core.** Among Linux tasks: nothing. A holder with interrupts off cannot be put aside, so nobody of its core ever finds the lock taken. The disk time itself is masked: the longest hold on record is 2,939 ms (flight 38, older than the split).
7. **Today against other cores.** The spin exists now: a Linux call against a native task on another core, for that one's hold.
8. **Two cores.** The second spins masked for all of the first's piece, and may lose again when it is freed. With n cores reading: n - 1 pieces, or more, as nobody queues. Both cores then answer no key and no flush, and do no work: two jobs that read are one job.
9. **What it is not.** Not the cause of the stick's "txn restarted on Busy": that comes from a disk that refused (`:1109`). A spin says nothing at all, so a counter of its time is the first thing to add.
10. **Cheapest cure** (the other seat's, and I agree): `native_obj_read` plans under the lock, reads without it, and checks the file's change number again, as `splitread` does for paths. Then a bound or a rest for masked waiters is hardly needed.
