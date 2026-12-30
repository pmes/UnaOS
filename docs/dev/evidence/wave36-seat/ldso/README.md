# LDSO: what the dynamic loader core was refusing (SR2137 onward)

`unaos/libs/sys/ldso_core`, judged under its host runner `ldrun`, loopback only, on the build container. `design.md` holds the two designs
that were asked for first (RELRO, TLS) as they were sent.

## The probe: fixtures/mini
A freestanding libc of one page (`libmini.c`) and a program over it, built by clang and ld.lld at test time. `tests/mini.rs` runs it.
No musl target is installed on this host, so `dyn_probe` (tests/host.rs) is NOT RUN here and cannot judge these cures.

## SR2137: the header table
rustc 1.101 nightly's `librustc_driver` and `libLLVM` have been through BOLT. Their `e_phoff` is 92,274,688 and 146,800,640. The loader took
a table that ends within the first 64 KiB of the file and said `program-header table out of range`: `rustc` was refused before anything
else. Red with that line, green after; go-red below.
