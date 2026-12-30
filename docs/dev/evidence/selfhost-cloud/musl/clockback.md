| toolchain | clock set back by | kind of clock | first edit not built, of 4 | second, 3 s later, not built, of 4 | compiled with nothing changed |
|---|---|---|---|---|---|
| glibc | 1 s | somebody set it | 0 | 0 | 0 |
| glibc | 1 s | nobody set it | 0 | 0 | 0 |
| glibc | 10 s | somebody set it | 4 | 4 | 0 |
| glibc | 10 s | nobody set it | 0 | 0 | 0 |
| glibc | 7200 s | somebody set it | 4 | 4 | 0 |
| glibc | 7200 s | nobody set it | 0 | 0 | 0 |
| musl | 1 s | somebody set it | 0 | 0 | 0 |
| musl | 1 s | nobody set it | 0 | 0 | 0 |
| musl | 10 s | somebody set it | 4 | 4 | 0 |
| musl | 10 s | nobody set it | 0 | 0 | 0 |
| musl | 7200 s | somebody set it | 4 | 4 | 0 |
| musl | 7200 s | nobody set it | 0 | 0 | 0 |
