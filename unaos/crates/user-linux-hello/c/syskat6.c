/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 The Architect & Una
 *
 * SELFBUILD7 (LEDGER SR10791) — SYSKAT6.LNX: known-answer tests for what rustc's own std and cargo hit after SELFBUILD6.
 * Freestanding (as syskat5.c), checked against the host Linux kernel first (arroyo runs it there before staging).
 * argv[1] = a file that exists and is not empty; argv[2] = a path that is free and may be created. Runs EVERY group, then prints one line
 *   "syskat6 ok fionbio=ok fionread=ok cloexec=ok utimens=ok link=ok statfs=ok random=ok checks=<n> fail=none"
 * and exits 0, or "syskat6 fail …" with each failed group as fail(<id>), exiting with the first failed id:
 *   fionbio 1 ioctl(FIONBIO, &1) on a pipe answers 0   2 F_GETFL then shows O_NONBLOCK   3 a read of the empty pipe is -EAGAIN
 *          4 a dup shares it (one open description)   5 the pipe's other end does not have it   6 FIONBIO(&0) clears it
 *          7 the access mode survives   8 F_SETFL's bit is the one FIONBIO(&0) clears   9 a socketpair end takes it, -EAGAIN
 *          10 an eventfd takes it, -EAGAIN   11 a regular file takes it   12 a bad pointer is -EFAULT   13 a closed fd is -EBADF
 *          14 a full pipe with it set answers a write -EAGAIN
 *   fionread 20 an empty pipe says 0   21 after 5 bytes, 5   22 after a read of 2, 3   23 a socket's waiting bytes
 *          24 a file says size - position   25 a bad pointer is -EFAULT   26 a closed fd is -EBADF   27 an eventfd is -ENOTTY
 *   cloexec 30 FIOCLEX sets FD_CLOEXEC   31 FIONCLEX clears it   32 a closed fd is -EBADF   33 an unknown request is -ENOTTY
 *   utimens 40 a new file   41 utimensat(path, {1000, 2000}): stat says 2000   42 UTIME_OMIT keeps the 2000   43 futimens sets 3000
 *          44 fstat says it too   45 NULL times are now   46 a bad nanosecond is -EINVAL   47 an absent path is -ENOENT
 *          48 bad pointers are -EFAULT   49 an unknown flag is -EINVAL
 *   link    60 an absent source is -ENOENT   61 a taken target is -EEXIST   62 a free one is 0, or -EPERM from a file system
 *          that keeps one name for a file (Linux answers so for FAT)
 *   statfs  70 a block size, a size, no more free than there is   71 fstatfs agrees   72 absent -ENOENT   73 a closed fd -EBADF
 *          74 a bad pointer -EFAULT
 *   random  80 64 bytes, not all zero   81 the next 64 differ   82 none asked, none given   83 a bad pointer -EFAULT
 *          84 an unknown flag -EINVAL   85 300 bytes: the last ones are set too
 */
typedef unsigned long u64;
typedef long i64;
typedef unsigned int u32;

static i64 sc6(i64 n, i64 a, i64 b, i64 c, i64 d, i64 e, i64 f)
{
    i64 r;
    register i64 r10 __asm__("r10") = d;
    register i64 r8 __asm__("r8") = e;
    register i64 r9 __asm__("r9") = f;
    __asm__ volatile ("syscall" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c), "r"(r10), "r"(r8), "r"(r9) : "rcx", "r11", "memory");
    return r;
}
#define S0(n) sc6(n, 0, 0, 0, 0, 0, 0)
#define S1(n, a) sc6(n, (i64)(a), 0, 0, 0, 0, 0)
#define S2(n, a, b) sc6(n, (i64)(a), (i64)(b), 0, 0, 0, 0)
#define S3(n, a, b, c) sc6(n, (i64)(a), (i64)(b), (i64)(c), 0, 0, 0)
#define S4(n, a, b, c, d) sc6(n, (i64)(a), (i64)(b), (i64)(c), (i64)(d), 0, 0)

static u64 slen(const char *s) { u64 n = 0; while (s[n]) n++; return n; }
static void out(const char *s) { S3(1, 1, s, slen(s)); }
static void outn(u64 v)
{
    char b[24];
    int i = 23;
    b[i] = 0;
    do { b[--i] = '0' + v % 10; v /= 10; } while (v);
    out(b + i);
}

static int checks, first_fail;
static int g_nb, g_nr, g_cx, g_ut, g_ln, g_fs, g_rn;
#define CHECK(g, id, cond) do { checks++; if (!(cond)) { if (!(g)) (g) = (id); if (!first_fail) first_fail = (id); goto g##_end; } } while (0)

static void verdict(const char *name, int g)
{
    out(" ");
    out(name);
    out("=");
    if (!g) { out("ok"); return; }
    out("fail(");
    outn((u64)g);
    out(")");
}


#define FIONBIO 0x5421
#define FIONREAD 0x541B
#define FIOCLEX 0x5451
#define FIONCLEX 0x5450
#define NONBLOCK 04000
#define EAGAIN 11
#define BADP ((void *)8)
#define NOFD 199
#define IOCTL(fd, r, p) S3(16, fd, r, p)
#define GETFL(fd) S2(72, fd, 3)
#define READ(fd, b, n) S3(0, fd, b, n)
#define WRITE(fd, b, n) S3(1, fd, b, n)

static char big[4096];

static void t_fionbio(const char *file)
{
    int p[2], q[2], s[2], on = 1, off = 0;
    i64 d, e, f, r;
    char b[8];
    CHECK(g_nb, 1, S2(293, p, 0) == 0 && IOCTL(p[0], FIONBIO, &on) == 0);
    CHECK(g_nb, 2, GETFL(p[0]) & NONBLOCK);
    CHECK(g_nb, 3, READ(p[0], b, 1) == -EAGAIN);
    d = S1(32, p[0]);
    CHECK(g_nb, 4, d >= 0 && (GETFL(d) & NONBLOCK));
    CHECK(g_nb, 5, !(GETFL(p[1]) & NONBLOCK));
    CHECK(g_nb, 6, IOCTL(d, FIONBIO, &off) == 0 && !(GETFL(p[0]) & NONBLOCK));
    CHECK(g_nb, 7, (GETFL(p[0]) & 3) == 0 && (GETFL(p[1]) & 3) == 1);
    CHECK(g_nb, 8, S3(72, p[0], 4, NONBLOCK) == 0 && IOCTL(p[0], FIONBIO, &off) == 0 && !(GETFL(p[0]) & NONBLOCK));
    CHECK(g_nb, 9, S4(53, 1, 1, 0, s) == 0 && IOCTL(s[0], FIONBIO, &on) == 0 && READ(s[0], b, 1) == -EAGAIN);
    e = S2(290, 0, 0);
    CHECK(g_nb, 10, e >= 0 && IOCTL(e, FIONBIO, &on) == 0 && READ(e, b, 8) == -EAGAIN);
    f = S4(257, -100, file, 0, 0);
    CHECK(g_nb, 11, f >= 0 && IOCTL(f, FIONBIO, &on) == 0 && (GETFL(f) & NONBLOCK));
    CHECK(g_nb, 12, IOCTL(p[0], FIONBIO, BADP) == -14);
    CHECK(g_nb, 13, IOCTL(NOFD, FIONBIO, &on) == -9);
    CHECK(g_nb, 14, S2(293, q, 0) == 0 && IOCTL(q[1], FIONBIO, &on) == 0);
    for (int i = 0; i < 4096; i++) if ((r = WRITE(q[1], big, sizeof big)) < 0) break;
    CHECK(g_nb, 14, r == -EAGAIN);
g_nb_end:;
}

static void t_fionread(const char *file)
{
    int p[2], s[2], n = 77;
    i64 f, e, size;
    char b[8];
    CHECK(g_nr, 20, S2(293, p, 0) == 0 && IOCTL(p[0], FIONREAD, &n) == 0 && n == 0);
    CHECK(g_nr, 21, WRITE(p[1], "hello", 5) == 5 && IOCTL(p[0], FIONREAD, &n) == 0 && n == 5);
    CHECK(g_nr, 22, READ(p[0], b, 2) == 2 && IOCTL(p[0], FIONREAD, &n) == 0 && n == 3);
    CHECK(g_nr, 23, S4(53, 1, 1, 0, s) == 0 && WRITE(s[1], "abcd", 4) == 4 && IOCTL(s[0], FIONREAD, &n) == 0 && n == 4);
    f = S4(257, -100, file, 0, 0);
    size = S3(8, f, 0, 2);
    CHECK(g_nr, 24, f >= 0 && size > 3 && S3(8, f, 3, 0) == 3 && IOCTL(f, FIONREAD, &n) == 0 && n == size - 3);
    CHECK(g_nr, 25, IOCTL(p[0], FIONREAD, BADP) == -14);
    CHECK(g_nr, 26, IOCTL(NOFD, FIONREAD, &n) == -9);
    e = S2(290, 0, 0);
    CHECK(g_nr, 27, e >= 0 && IOCTL(e, FIONREAD, &n) == -25);
g_nr_end:;
}

static void t_cloexec(void)
{
    int p[2];
    CHECK(g_cx, 30, S2(293, p, 0) == 0 && IOCTL(p[0], FIOCLEX, 0) == 0 && S2(72, p[0], 1) == 1);
    CHECK(g_cx, 31, IOCTL(p[0], FIONCLEX, 0) == 0 && S2(72, p[0], 1) == 0);
    CHECK(g_cx, 32, IOCTL(NOFD, FIOCLEX, 0) == -9);
    CHECK(g_cx, 33, IOCTL(p[0], 0x54FF, 0) == -25);
g_cx_end:;
}

struct ts { i64 s, ns; };
#define UTIMENS(d, p, t, f) S4(280, d, p, t, f)
static i64 mtime(const char *path) { i64 b[18]; return S4(262, -100, path, b, 0) == 0 ? b[11] : -1; }
static i64 fmtime(i64 fd) { i64 b[18]; return S2(5, fd, b) == 0 ? b[11] : -1; }

static void t_utimens(const char *file)
{
    struct ts a[2] = { { 1000, 0 }, { 2000, 0 } }, o[2] = { { 1500, 0 }, { 0, 0x3ffffffe } }, g[2] = { { 3000, 0 }, { 3000, 0 } }, x[2] = { { 1, 0 }, { 1, 2000000000 } };
    i64 f = S4(257, -100, file, 0102, 0644);
    CHECK(g_ut, 40, f >= 0 && WRITE(f, "x", 1) == 1);
    CHECK(g_ut, 41, UTIMENS(-100, file, a, 0) == 0 && mtime(file) == 2000);
    CHECK(g_ut, 42, UTIMENS(-100, file, o, 0) == 0 && mtime(file) == 2000);
    CHECK(g_ut, 43, UTIMENS(f, 0, g, 0) == 0 && mtime(file) == 3000);
    CHECK(g_ut, 44, fmtime(f) == 3000);
    CHECK(g_ut, 45, UTIMENS(-100, file, 0, 0) == 0 && mtime(file) > 1700000000);
    CHECK(g_ut, 46, UTIMENS(-100, file, x, 0) == -22);
    CHECK(g_ut, 47, UTIMENS(-100, "no/such/file", a, 0) == -2);
    CHECK(g_ut, 48, UTIMENS(-100, file, BADP, 0) == -14 && UTIMENS(-100, BADP, a, 0) == -14);
    CHECK(g_ut, 49, UTIMENS(-100, file, a, 0x8000) == -22);
g_ut_end:;
}

static void t_link(const char *file, const char *have)
{
    static char two[512];
    u64 n = slen(file);
    i64 r;
    for (u64 i = 0; i < n && i < 500; i++) two[i] = file[i];
    two[n < 500 ? n : 500] = '2';
    CHECK(g_ln, 60, sc6(265, -100, (i64)"no/such/file", -100, (i64)two, 0, 0) == -2);
    CHECK(g_ln, 61, sc6(265, -100, (i64)file, -100, (i64)have, 0, 0) == -17);
    r = sc6(265, -100, (i64)file, -100, (i64)two, 0, 0);
    if (r == 0) S1(87, two);
    CHECK(g_ln, 62, r == 0 || r == -1);
g_ln_end:;
}

static void t_statfs(const char *file)
{
    u64 a[15], b[15];
    i64 f = S4(257, -100, file, 0, 0);
    CHECK(g_fs, 70, S2(137, file, a) == 0 && a[1] >= 512 && a[2] > 0 && a[3] <= a[2] && a[4] <= a[2]);
    CHECK(g_fs, 71, S2(138, f, b) == 0 && b[1] == a[1] && b[2] == a[2] && b[0] == a[0]);
    CHECK(g_fs, 72, S2(137, "no/such/file", a) == -2);
    CHECK(g_fs, 73, S2(138, NOFD, a) == -9);
    CHECK(g_fs, 74, S2(137, file, BADP) == -14);
g_fs_end:;
}

static void t_random(void)
{
    static unsigned char a[300], b[64];
    int set = 0, same = 1, tail = 0;
    CHECK(g_rn, 80, S3(318, a, 64, 0) == 64);
    for (int i = 0; i < 64; i++) set |= a[i];
    CHECK(g_rn, 80, set);
    CHECK(g_rn, 81, S3(318, b, 64, 0) == 64);
    for (int i = 0; i < 64; i++) same &= a[i] == b[i];
    CHECK(g_rn, 81, !same);
    CHECK(g_rn, 82, S3(318, a, 0, 0) == 0);
    CHECK(g_rn, 83, S3(318, BADP, 16, 0) == -14);
    CHECK(g_rn, 84, S3(318, a, 16, 0x100) == -22);
    CHECK(g_rn, 85, S3(318, a, 300, 0) == 300);
    for (int i = 256; i < 300; i++) tail |= a[i];
    CHECK(g_rn, 85, tail);
g_rn_end:;
}

void cmain(u64 *sp)
{
    const char *file = sp[0] > 1 ? (const char *)sp[2] : "/dev/null";
    t_fionbio(file);
    t_fionread(file);
    t_cloexec();
    if (sp[0] > 2) {
        const char *mine = (const char *)sp[3];
        t_utimens(mine);
        t_link(mine, file);
        t_statfs(mine);
        S1(87, mine);
    } else {
        g_ut = g_ln = g_fs = first_fail = 40;
    }
    t_random();
    out(first_fail ? "syskat6 fail" : "syskat6 ok");
    verdict("fionbio", g_nb);
    verdict("fionread", g_nr);
    verdict("cloexec", g_cx);
    verdict("utimens", g_ut);
    verdict("link", g_ln);
    verdict("statfs", g_fs);
    verdict("random", g_rn);
    out(" checks=");
    outn((u64)checks);
    out(" fail=");
    if (first_fail) outn((u64)first_fail); else out("none");
    out("\n");
    S1(231, first_fail);
    for (;;) ;
}
__asm__(".globl _start\n_start:\n  mov %rsp, %rdi\n  and $-16, %rsp\n  call cmain\n  hlt\n");
