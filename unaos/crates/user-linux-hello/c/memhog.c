/* SPDX-License-Identifier: GPL-3.0-or-later
 * memhog.c -- MEMHOG.LNX (LEDGER SR10809): programs that take memory until there is no more. Freestanding, static. argv[1]:
 *   <n>    at most n MiB, 16 MiB at a time, each page touched, until mmap says -ENOMEM; then 15 children at once, each waiting on a
 *          pipe: every fork gives a child or -ENOMEM (-EAGAIN), nothing else; the children gone and the memory given back, one more
 *          fork works and new memory is there and zero. "memhog ok held_mib=<n> forked=<n> refused=<n> after=ok"
 *   two    two children: 200 MiB, and all that is left; "memhog holding" while both hold it for 20 s; both end well. "memhog ok two"
 *   small  a child takes all there is and rests; this one then touches 64 MiB it mapped before: the child, the largest, is ended by
 *          signal 9 and this one goes on with all its bytes. "memhog ok small"
 *   write <file>  64 MiB in one writev of 64 pieces, then the length and the last bytes looked at. "memhog ok write"
 *   read  its stdin to the end; the exit code is the number of bytes (200 at most)
 * Else "memhog fail at=<id> rc=<errno> ..." and exit 1.
 */
typedef unsigned long u64;
typedef long i64;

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
#define S3(n, a, b, c) sc6(n, (i64)(a), (i64)(b), (i64)(c), 0, 0, 0)

#define CHUNK (16UL << 20)
#define MOST 16384 /* chunks: 256 GiB */

static void out(const char *s) { u64 n = 0; while (s[n]) n++; S3(1, 1, s, n); }
static void outn(u64 v)
{
    char b[24];
    int i = 23;
    b[i] = 0;
    do { b[--i] = '0' + v % 10; v /= 10; } while (v);
    out(b + i);
}
static i64 map(void) { return sc6(9, 0, CHUNK, 3, 0x22, -1, 0); }
static i64 at[MOST];
static u64 held;
static int forked, refused, bad;
static i64 bad_rc;
static void fail(int id, i64 rc) { if (!bad) { bad = id; bad_rc = rc; } }

/* Take up to `want` MiB; stops when mmap says there is no more. */
static u64 n;
static void take(u64 want)
{
    while (!bad && held >> 20 < want && n < MOST) {
        i64 m = map();
        if (m < 0) { if (m != -12) fail(2, m); break; }
        at[n++] = m;
        for (u64 done = 0; done < CHUNK && held >> 20 < want; done += 4096, held += 4096) *(volatile u64 *)(m + done) = m + done;
    }
}
static int whole(void)
{
    for (u64 i = 0; i < held; i += 4096) {
        u64 v = (u64)at[i / CHUNK] + i % CHUNK;
        if (*(volatile u64 *)v != v) return 0;
    }
    return 1;
}
static i64 end_of(i64 pid)
{
    i64 st = 0;
    return sc6(61, pid, (i64)&st, 0, 0, 0, 0) == pid ? st & 0xffff : -1;
}
/* A child that takes `want` MiB, says so by a byte in `up`, and holds them until `go` has no writer. */
static i64 holder(u64 want, int *up, int *go)
{
    i64 pid = S0(57);
    char c = 'x';
    if (pid) return pid;
    S1(3, go[1]);
    held = 0;
    n = 0;
    take(want);
    S3(1, up[1], &c, 1);
    S3(0, go[0], &c, 1);
    S1(231, !bad && held >= 128UL << 20 && whole() ? 7 : 1);
    return 0;
}
static void two(void)
{
    int up[2], go[2];
    char c;
    i64 a, b, t[2] = { 20, 0 };
    if (S1(22, up) || S1(22, go)) { fail(20, 0); return; }
    a = holder(200, up, go);
    if (a < 0 || S3(0, up[0], &c, 1) != 1) fail(21, a);
    b = holder(1000000, up, go);
    if (b < 0 || S3(0, up[0], &c, 1) != 1) fail(22, b);
    out("memhog holding\n");
    sc6(35, (i64)t, 0, 0, 0, 0, 0);
    S1(3, go[1]);
    if (end_of(a) != 7 << 8) fail(23, 0);
    if (end_of(b) != 7 << 8) fail(24, 0);
    out(bad ? "memhog fail two at=" : "memhog ok two\n");
}
static void small(void)
{
    int up[2], go[2];
    char c;
    i64 b, st, m = sc6(9, 0, 64 << 20, 3, 0x22, -1, 0);
    if (m < 0 || S1(22, up) || S1(22, go)) { fail(30, m); return; }
    b = holder(1000000, up, go);
    if (b < 0 || S3(0, up[0], &c, 1) != 1) fail(31, b);
    for (u64 i = 0; i < 64UL << 20; i += 4096) *(volatile u64 *)(m + i) = i + 1;
    for (u64 i = 0; i < 64UL << 20; i += 4096) if (*(volatile u64 *)(m + i) != i + 1) fail(32, (i64)i);
    S1(3, go[1]);
    st = end_of(b);
    if (st != 9) fail(33, st);
    out(bad ? "memhog fail small at=" : "memhog ok small\n");
}

static void writes(const char *file)
{
    static u64 v[128];
    u64 b[2] = { 0, 0 };
    i64 m = sc6(9, 0, 1 << 20, 3, 0x22, -1, 0), f = S3(2, file, 01102, 0644), r;
    if (m < 0 || f < 0) { fail(40, m < 0 ? m : f); return; }
    for (u64 i = 0; i < 1 << 20; i += 8) *(volatile u64 *)(m + i) = i ^ 0x5a5a;
    for (int i = 0; i < 64; i++) { v[2 * i] = (u64)m; v[2 * i + 1] = 1 << 20; }
    r = S3(20, f, v, 64);
    if (r != 64 << 20) fail(41, r);
    if (sc6(17, f, (i64)b, 16, (64 << 20) - 8, 0, 0) != 8 || b[0] != (((1 << 20) - 8) ^ 0x5a5a)) fail(42, 0);
    S1(3, f);
    out(bad ? "memhog fail write at=" : "memhog ok write\n");
}

void cmain(u64 *sp)
{
    u64 want = 0;
    i64 pid[15], p[1], st;
    int fd[2];
    const char *a = sp[0] > 1 ? (const char *)sp[2] : "0";
    if (*a == 'r') {
        char c[64];
        while ((st = S3(0, 0, c, 64)) > 0) want += (u64)st;
        S1(231, st < 0 ? 255 : want < 200 ? want : 200);
    }
    if (*a == 't' || *a == 's' || *a == 'w') {
        if (*a == 't') two(); else if (*a == 's') small(); else writes((const char *)sp[3]);
        if (bad) { outn((u64)bad); out(" rc="); outn((u64)(bad_rc < 0 ? -bad_rc : bad_rc)); out("\n"); }
        S1(231, bad ? 1 : 0);
    }
    while (*a >= '0' && *a <= '9') want = want * 10 + (u64)(*a++ - '0');
    if (S1(22, fd)) fail(1, 0);
    take(want);
    for (int i = 0; i < 15 && !bad; i++) {
        pid[forked] = S0(57);
        if (pid[forked] == 0) {
            char c;
            S1(3, fd[1]);
            S3(0, fd[0], &c, 1);
            S1(231, 7);
        }
        if (pid[forked] > 0) forked++;
        else if (pid[forked] == -12 || pid[forked] == -11) refused++;
        else fail(4, pid[forked]);
    }
    S1(3, fd[1]);
    for (int i = 0; i < forked; i++) {
        st = 0;
        if (sc6(61, pid[i], (i64)&st, 0, 0, 0, 0) != pid[i] || (st & 0xffff) != 7 << 8) fail(5, st);
    }
    if (!whole()) fail(9, 0);
    for (u64 i = 0; i < n; i++) if (sc6(11, at[i], CHUNK, 0, 0, 0, 0)) fail(6, 0);
    p[0] = map();
    if (p[0] < 0 || *(volatile u64 *)(p[0] + 8192)) fail(7, p[0]);
    else *(volatile u64 *)(p[0] + 8192) = 1;
    p[0] = S0(57);
    if (p[0] == 0) S1(231, 7);
    st = 0;
    if (p[0] < 0 || sc6(61, p[0], (i64)&st, 0, 0, 0, 0) != p[0] || (st & 0xffff) != 7 << 8) fail(8, p[0]);
    out(bad ? "memhog fail" : "memhog ok");
    if (bad) { out(" at="); outn((u64)bad); out(" rc="); outn((u64)-bad_rc); }
    out(" held_mib="); outn(held >> 20);
    out(" forked="); outn((u64)forked);
    out(" refused="); outn((u64)refused);
    out(bad ? "\n" : " after=ok\n");
    S1(231, bad ? 1 : 0);
}
__asm__(".globl _start\n_start:\n  mov %rsp, %rdi\n  and $-16, %rsp\n  call cmain\n  hlt\n");
