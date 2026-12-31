# ROAD1 cold read (DRAFT, in progress)

A = 505825219, B = 9db32bac6. Read only; nothing built or run.

1. HIGH, steps 3 to 6, A and B, READ. The first-user form keys the running volume (`fs/users.rs:4062-4101`), which sets
   `root_unlocked()` (`fs/unafs.rs:4423-4430`). `install ssd --write --beside` then refuses at `install/selfinstall.rs:235` and `:1724`
   (B `:281-295`, `:2031`): "not-copyable (... opens only with its key). Nothing was written." The dry run never asks and prints a
   clean plan and token. Recovery words shown and a finished install exclude each other.
