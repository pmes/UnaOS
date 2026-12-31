# Shortcuts already in UnaOS

The owner asked on 2026-12-31 whether the compiler-through-Linux was the last
shortcut. It is not. Two readers swept the tree that boots (exec-join-stage),
by reading only; nothing was run.

- `KERNEL.md`: 231 findings. STAND-IN 98 (32 of them tests that can pass with
  a part skipped), TOY LIMIT 66, SLOW BY DESIGN 34, SECURITY 13, DROPS DATA 12,
  ONE-ARCH 6, HANG 2.
- `USERSPACE.md`: 193 findings. SHELL 51, TOY LIMIT 45, BORROWED 29, BUILD
  CRUTCH 23, DUPLICATE 21, DOC CLAIM 16, LOSES DATA 8.

NOT COMPLETE. Each file says at its end what was not read (large parts of
drivers, video, the file system, the host-side folders, the installer were
searched by word only). About 920 marker lines ("for now", "TODO") were not
judged one by one. The cloud seat adds what its readers know, one line each.
- `CLOUD-ADDITIONS.md`: ten more from the cloud seat's readers (file system losses, the installer hole, the decoder, the new work's own marked stand-ins).
