/* SPDX-License-Identifier: GPL-3.0-or-later
 * memhog.c -- MEMHOG.LNX (LEDGER SR10809): a program that takes memory until it is refused and then forks. Freestanding, static.
 *   argv[1] = the most MiB to take. Each page is first touched inside read(/dev/zero), so a refusal is an error and not the end.
 *   hold   memory is taken 64 MiB at a time until mmap or read refuses, or argv[1] is reached
 *   fork   15 children at once, each waiting on a pipe: every fork gives a child or -ENOMEM (-EAGAIN), nothing else
 *   after  the children gone and the memory given back, one more fork works and new memory is there and zero
 * Prints "memhog ok held_mib=<n> forked=<n> refused=<n> after=ok" and exits 0; "memhog fail at=<id> rc=<errno> ..." and exits 1.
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

#define CHUNK (64UL << 20)
#define MOST 4096 /* chunks: 256 GiB */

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

void cmain(u64 *sp)
{
    u64 want = 0, n = 0, done;
    i64 z = S3(2, "/dev/zero", 0, 0), pid[15], p[1], st;
    int fd[2];
    const char *a = sp[0] > 1 ? (const char *)sp[2] : "0";
    while (*a >= '0' && *a <= '9') want = want * 10 + (u64)(*a++ - '0');
    if (z < 0 || S1(22, fd)) fail(1, z);
    while (!bad && held >> 20 < want && n < MOST) {
        i64 m = map(), r = 1;
        if (m < 0) { if (m != -12) fail(2, m); break; }
        at[n++] = m;
        for (done = 0; done < CHUNK && (held + done) >> 20 < want; done += (u64)r) {
            r = S3(0, z, m + done, 65536);
            if (r <= 0) break;
        }
        held += done;
        if (r <= 0) { if (r != -12 && r != -14) fail(3, r); break; }
    }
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
