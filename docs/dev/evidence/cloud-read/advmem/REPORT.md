# advmem: adversarial read of the memory rule for Linux programs (tree e565e58a3) - DRAFT, being written

Short list (details and proof follow in later commits):
1. Page tables are not in `held`, never given back by munmap/madvise: a program with held ~0 can own 1 GiB; the others are ended for it.
2. Every process exit leaks its ProcInfo+LinuxProc+range-list capacity on the 256 MiB kernel heap (dying stack runs no destructors).
3. Output without a newline grows a kernel String without bound (mod.rs drain_out) -> kernel panic.
4. A freed zombie stays in TABLE with its pml4; the next fork gets the same frame; cur_info finds the zombie.
5. munmap makes ranges past max_map_count and past the heap floor.
6. The low-memory card counts mapped kept pages as free: it may never be shown.
7. pipe/socket buffers, open directories: filled after the only heap check.
8. exec / first signal at full memory end the caller, not the largest, and nobody is told.
