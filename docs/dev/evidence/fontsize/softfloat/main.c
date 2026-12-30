// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// FONTSIZE (LEDGER SR10610): times lib.rs. One line of input a job: `open FILE`, `glyph FILE WGHT GID PX`, `glyphs FILE WGHT PX`
// (every glyph, the worst named), `shape FILE WGHT TEXTFILE`, `draw FILE TEXTFILE PX` (cold), `twice FILE TEXTFILE PX` (and once more), `rows FILE TEXTFILE PX` (row by row),
// `console FILE CELLS TIMES` (cell by cell). CPU time of this thread, the least of
// `runs` runs, so another process on the host adds little.
#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
typedef unsigned char u8;
size_t fs_open(const u8 *, size_t), fs_glyphs(const u8 *, size_t);
size_t fs_glyph(const u8 *, size_t, unsigned, unsigned, unsigned);
size_t fs_shape(const u8 *, size_t, unsigned, const u8 *, size_t);
size_t fs_draw(const u8 *, size_t, const u8 *, size_t, unsigned, size_t), fs_rows(const u8 *, size_t, const u8 *, size_t, unsigned), fs_console(const u8 *, size_t, size_t, size_t);
static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_THREAD_CPUTIME_ID, &t);
    return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}
static u8 *slurp(const char *p, size_t *n) {
    FILE *f = fopen(p, "rb");
    if (!f) { perror(p); exit(1); }
    fseek(f, 0, SEEK_END);
    *n = ftell(f);
    rewind(f);
    u8 *b = malloc(*n + 1);
    if (fread(b, 1, *n, f) != *n) exit(1);
    fclose(f);
    return b;
}
#define BEST(ms, r, runs, call) do { ms = 1e30; for (int k = 0; k < (runs); k++) { double t0_ = now(); r = call; t0_ = now() - t0_; if (t0_ < ms) ms = t0_; } } while (0)
int main(void) {
    char line[4096], op[16], a[2048], b[2048];
    while (fgets(line, sizeof line, stdin)) {
        size_t n, tn, r = 0;
        unsigned w, g, px;
        double ms;
        if (sscanf(line, "%15s %2047s", op, a) != 2) continue;
        u8 *f = slurp(a, &n);
        const char *name = strrchr(a, '/') ? strrchr(a, '/') + 1 : a;
        if (!strcmp(op, "open")) {
            BEST(ms, r, 5, fs_open(f, n));
            printf("open   %-44s %8zu B %10.3f ms  opened=%zu\n", name, n, ms, r);
        } else if (!strcmp(op, "glyph") && sscanf(line, "%*s %*s %u %u %u", &w, &g, &px) == 3) {
            BEST(ms, r, 5, fs_glyph(f, n, w, g, px));
            printf("glyph  %-44s wght=%-3u gid=%-5u %4u px %10.3f ms  bytes=%zu\n", name, w, g, px, ms, r);
        } else if (!strcmp(op, "glyphs") && sscanf(line, "%*s %*s %u %u", &w, &px) == 2) {
            double worst = 0, sum = 0;
            unsigned at = 0, all = fs_glyphs(f, n);
            for (g = 0; g < all; g++) {
                BEST(ms, r, 2, fs_glyph(f, n, w, g, px));
                sum += ms;
                if (ms > worst) worst = ms, at = g;
            }
            printf("glyphs %-44s wght=%-3u %4u px worst %8.3f ms (gid %u), mean %.3f ms of %u\n", name, w, px, worst, at, sum / all, all);
        } else if (!strcmp(op, "shape") && sscanf(line, "%*s %*s %u %2047s", &w, b) == 2) {
            u8 *t = slurp(b, &tn);
            BEST(ms, r, 5, fs_shape(f, n, w, t, tn));
            printf("shape  %-44s wght=%-3u %-22s %6zu B %10.3f ms  glyphs=%zu\n", name, w, strrchr(b, '/') + 1, tn, ms, r);
        } else if ((!strcmp(op, "draw") || !strcmp(op, "twice") || !strcmp(op, "rows")) && sscanf(line, "%*s %*s %2047s %u", b, &px) == 2) {
            u8 *t = slurp(b, &tn);
            BEST(ms, r, 3, *op == 'r' ? fs_rows(f, n, t, tn, px) : fs_draw(f, n, t, tn, px, *op == 't' ? 2 : 1));
            printf("%-6s %-44s %-22s %6zu B %4u px %10.3f ms  ink=%zu\n", op, name, strrchr(b, '/') + 1, tn, px, ms, r);
        } else if (!strcmp(op, "console") && sscanf(line, "%*s %*s %u %u", &w, &g) == 2) {
            BEST(ms, r, 3, fs_console(f, n, w, g));
            printf("console %-44s %u cells, %u times %10.3f ms  ink=%zu\n", name, w, g, ms, r);
        }
        fflush(stdout);
        free(f);
    }
}
