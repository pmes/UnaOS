# Seat addendum to the storage driver contract sheet (tree 99a98dab6)

Read by the seat in full: drivers/block.rs 1522-1600, 2613-2660.

1. `write_blocks` (block.rs:1522): the FRGUARD default-write guard runs only under
   `cfg(all(target_arch = "x86_64", feature = "sdhcblk"))` (:1528-1529). The comment at :1523-1527 says the aarch64
   arm guards only the single-block `write_block`. Settles GAP-block's open item "the body of write_blocks".
2. `write_blocks` on aarch64 baremetal with the SD backend loops `emmc2::write_block_512` once per block (:1534-1540):
   a counted write is N single-block CMD24 writes, each durable by itself, and a failure at block i leaves blocks
   0..i written with no report of how many.
3. `write_blocks` over USB: every non-Passed CSW and every transport error becomes `BlockError::Io` after
   `io_cause_witness` prints it (:1549-1555). The kind is lost here for writes, as the sheet says for reads.
4. `handle_write_veto` (block.rs:2613): the `Global` arm DOES consult `default_writable()` (:2618). Settles
   GAP-block's open item. `Usb` answers None for every registry index (:2626). `Ahci` and `Nvme` always veto (:2637).
