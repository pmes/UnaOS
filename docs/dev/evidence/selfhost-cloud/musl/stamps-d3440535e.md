The rule of unafs-records.md R7a at d3440535e, una-lane 2e15d8d95. (matrix.md, keepdate.md and clockback.md are the rule at 9c41ff594, una-lane 633160b3e.)

| toolchain | build outputs | brought in by | edited after the build | the volume was ahead by, at most | not built, of 4 |
|---|---|---|---|---|---|
| glibc | with room | cp | 0 s | 0 ms | 0 |
| glibc | with room | cp | 2 s | 0 ms | 0 |
| glibc | without room | cp | 0 s | 1972 ms | 4 |
| glibc | without room | cp | 1 s | 1795 ms | 3 |
| glibc | without room | cp | 2 s | 1894 ms | 0 |
| glibc | with room | tar | 0 s | 0 ms | 0 |
| glibc | with room | tar | 2 s | 0 ms | 0 |
| glibc | without room | tar | 0 s | 1948 ms | 4 |
| glibc | without room | tar | 1 s | 1944 ms | 3 |
| glibc | without room | tar | 2 s | 1882 ms | 0 |
| glibc | with room | cp | 2 s, clock 10 s back | 0 ms | 4 |
| glibc | with room | cp | 12 s, clock 10 s back | 0 ms | 0 |
| musl | with room | cp | 0 s | 0 ms | 0 |
| musl | with room | cp | 2 s | 0 ms | 0 |
| musl | without room | cp | 0 s | 1912 ms | 4 |
| musl | without room | cp | 1 s | 1896 ms | 2 |
| musl | without room | cp | 2 s | 1509 ms | 0 |
| musl | with room | tar | 0 s | 0 ms | 0 |
| musl | with room | tar | 2 s | 0 ms | 0 |
| musl | without room | tar | 0 s | 1849 ms | 4 |
| musl | without room | tar | 1 s | 1627 ms | 1 |
| musl | without room | tar | 2 s | 1978 ms | 0 |
| musl | with room | cp | 2 s, clock 10 s back | 0 ms | 4 |
| musl | with room | cp | 12 s, clock 10 s back | 0 ms | 0 |

| toolchain | clock set back by | kind of clock | first edit not built, of 4 | second, 3 s later, not built, of 4 | compiled with nothing changed |
|---|---|---|---|---|---|
| glibc | 1 s | somebody set it | 0 | 0 | 0 |
| glibc | 1 s | nobody set it | 0 | 0 | 0 |
| glibc | 10 s | somebody set it | 0 | 0 | 0 |
| glibc | 10 s | nobody set it | 0 | 0 | 0 |
| glibc | 7200 s | somebody set it | 0 | 0 | 0 |
| glibc | 7200 s | nobody set it | 0 | 0 | 0 |
| glibc | 90000 s | somebody set it | 4 | 4 | 0 |
| glibc | 90000 s | nobody set it | 0 | 0 | 0 |
| musl | 1 s | somebody set it | 0 | 0 | 0 |
| musl | 1 s | nobody set it | 0 | 0 | 0 |
| musl | 10 s | somebody set it | 0 | 0 | 0 |
| musl | 10 s | nobody set it | 0 | 0 | 0 |
| musl | 7200 s | somebody set it | 0 | 0 | 0 |
| musl | 7200 s | nobody set it | 0 | 0 | 0 |
| musl | 90000 s | somebody set it | 4 | 4 | 0 |
| musl | 90000 s | nobody set it | 0 | 0 | 0 |
