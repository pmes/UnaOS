/* SPDX-License-Identifier: GPL-3.0-or-later
 * syskat7.c -- SYSKAT7.LNX, SELFBUILD7 (LEDGER SR10799): what cargo and rustc ask of threads, signals and execve. Freestanding,
 * static; host-checked on Linux first. argv[1] = a path that is free and may be created.
 *   threads 1..64 live at once beside the first, and one more is made or refused with -EAGAIN, each asleep on a futex, woken by one FUTEX_WAKE; every one ran
 *   sigmask 10 a thread blocks every signal: the first thread's mask is unchanged   11 a signal to the process still runs its
 *           handler   12 the thread ends with all blocked: still so   13 a new thread starts with its creator's mask
 *   eintr   20 tgkill(SIGUSR1) to a thread asleep in read(pipe): the read is -EINTR   21 the handler ran in that thread
 *           22 a thread that is not of the process is -ESRCH
 *   cloexec 30 every kind of descriptor opened O_CLOEXEC is closed by execve, one without it is open   31 the parent's recvfrom
 *           on the socketpair answers 0 when the execve worked   32 clone(VM|VFORK) + execve (posix_spawn)
 *   mtime   40 fstat, stat, statx by fd and by path give one time, a real one   41 faccessat2
 *   dev     50 /dev/null reads end and writes vanish, it is a character device   51 /dev/zero reads zeros
 *           52 rename over an existing file replaces it   53 a program shows an execute bit, a text file does not
 *           54 AT_FDCWD with the upper half of the register clear names the working folder
 *           58 59 fcntl record locks: refused, told, granted beside, waited for, given up
 *           60 61 existence before permission: mkdir, open O_EXCL, unlink, rmdir, rename
 *           42 to 48 the times of a file: the same from 5, 6, 262 and 332 as from 4, new, and as set by 280, 261 and 235
 *           49 a time set by descriptor (cp -p, tar) is kept exactly
 *           65 no name under /dev is changed (on UnaOS only)
 *           62 63 64 limits, modes and owners granted hold; execve with 2,001 arguments
 *           66 two maps side by side: the middle of both unmapped, the ends keep their bytes, the hole is not mapped
 *           67 half of such a map made read-only: a store there is refused, beside it not; made writable again, and a page of it moved
 *           68 3,000 maps of a page, every second one unmapped, the rest keep their bytes, all unmapped
 *   ask     69 a pipe and a file have no terminal size (-ENOTTY)   70 sched_yield is 0, membarrier's question 0 or more, or -ENOSYS
 *           71 clock_nanosleep: a time gone by is no wait, a time to come is reached, on both clocks; a bad clock or time -EINVAL
 *           72 a sleep that a signal ends says -EINTR and what was left   73 a file without the execute bit, and a folder, are
 *           -EACCES to execve, the file to access(X_OK) too   74 a `#!` file runs its program with the line's argument and its own
 *           name   75 fsync of a file is 0, of a pipe -EINVAL, of no descriptor -EBADF; sync and syncfs answer 0
 *           78 fsync of a folder
 *           77 a rename onto a file that is open and mapped: the name is the new file's, the descriptor and the map keep the old bytes
 *           76 chmod 0444 is -EPERM (on UnaOS only: the volume keeps no mode)
 *   clock   55 REALTIME is a real date and agrees with a file written now   56 MONOTONIC does not go back   57 a bad id is -EINVAL
 * Prints "syskat7 ok threads=64 sigmask=ok eintr=ok cloexec=ok mtime=ok dev=ok ask=ok clock=ok clock_ns=<per call> checks=<n>" and exits 0.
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
static int g_th, g_sm, g_ei, g_ce, g_mt, g_dv, g_as, g_ck;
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


i64 kclone(u64 flags, void *stack_top, int *ptid, int *ctid, u64 tls, void (*fn)(void *), void *arg);
__asm__(
    ".globl kclone\nkclone:\n"
    "  mov 8(%rsp), %rax\n  sub $16, %rsi\n  mov %r9, 0(%rsi)\n  mov %rax, 8(%rsi)\n"
    "  mov %rcx, %r10\n  mov $56, %eax\n  syscall\n  test %rax, %rax\n  jz 1f\n  ret\n"
    "1:\n  xor %ebp, %ebp\n  pop %rax\n  pop %rdi\n  call *%rax\n  xor %edi, %edi\n  mov $60, %eax\n  syscall\n  hlt\n"
    ".globl krestore\nkrestore:\n  mov $15, %eax\n  syscall\n");
void krestore(void);

#define THREAD 0x350f00UL /* VM|FS|FILES|SIGHAND|THREAD|SYSVSEM|PARENT_SETTID|CHILD_CLEARTID */
#define NT 64
#define STK 16384
#define USR1 10
#define USR2 12
#define ALL (~0UL)
static char stacks[NT + 8][STK] __attribute__((aligned(16)));
static volatile int tidw[NT + 8], ran, gate, step, blocked_step;
static volatile int hits1, hits2, hit_tid;
static volatile i64 read_rc;
static volatile u64 child_mask;
static int pp[2];
static char **envp;
static const char *self;

static void sleep_ms(i64 ms) { i64 t[2] = { ms / 1000, ms % 1000 * 1000000 }; S2(35, t, 0); }
static void fwait(volatile int *w, int v) { S4(202, w, 128, v, 0); }
static void fwake(volatile int *w) { S3(202, w, 129, 0x7fffffff); }
static i64 thread(int i, void (*fn)(void *)) { return kclone(THREAD, stacks[i] + STK, (int *)&tidw[i], (int *)&tidw[i], 0, fn, 0); }
static void join(int i) { int v; while ((v = tidw[i]) != 0) S4(202, &tidw[i], 0, v, 0); }
static void until(volatile int *w, int v) { for (int i = 0; i < 5000 && *w < v; i++) sleep_ms(1); }

static void sleeper(void *a)
{
    (void)a;
    __atomic_add_fetch(&ran, 1, __ATOMIC_SEQ_CST);
    while (!gate) fwait(&gate, 0);
}

static void t_threads(void)
{
    int made = 0;
    i64 more;
    for (int i = 0; i < NT; i++) made += thread(i, sleeper) > 0;
    until(&ran, NT);
    more = thread(NT + 3, sleeper);
    gate = 1;
    fwake(&gate);
    if (more > 0) join(NT + 3); /* a host has room for it */
    CHECK(g_th, 1, made == NT && ran >= NT && (more > 0 || more == -11));
    for (int i = 0; i < NT; i++) join(i);
g_th_end:;
}

static void on_sig(int s)
{
    if (s == USR1) { hits1++; hit_tid = (int)S0(186); } else hits2++;
}
static i64 handle(int s)
{
    u64 a[4] = { (u64)on_sig, 0x04000000, (u64)krestore, 0 };
    return S4(13, s, a, 0, 8);
}
static u64 mask(void) { u64 m = 0; S4(14, 0, 0, &m, 8); return m; }

static void blocker(void *a)
{
    u64 all = ALL;
    (void)a;
    child_mask = mask();
    S4(14, 0, &all, 0, 8);
    blocked_step = 1;
    fwake(&blocked_step);
    while (step < 1) fwait(&step, 0);
}

static void t_sigmask(void)
{
    u64 one = 1UL << 4, none = 0;
    CHECK(g_sm, 10, handle(USR2) == 0 && S4(14, 2, &one, 0, 8) == 0 && thread(NT, blocker) > 0);
    until(&blocked_step, 1);
    CHECK(g_sm, 10, mask() == one);
    S2(62, S0(39), USR2);
    until(&hits2, 1);
    CHECK(g_sm, 11, hits2 == 1);
    step = 1;
    fwake(&step);
    join(NT);
    CHECK(g_sm, 12, mask() == one);
    S2(62, S0(39), USR2);
    until(&hits2, 2);
    CHECK(g_sm, 12, hits2 == 2);
    CHECK(g_sm, 13, child_mask == one);
g_sm_end:
    S4(14, 2, &none, 0, 8);
}

static void reader(void *a)
{
    char b[4];
    (void)a;
    read_rc = 1;
    read_rc = S3(0, pp[0], b, 1);
}

static void t_eintr(void)
{
    int tid;
    CHECK(g_ei, 20, handle(USR1) == 0 && S2(293, pp, 0) == 0);
    tid = (int)thread(NT + 1, reader);
    CHECK(g_ei, 20, tid > 0);
    for (int i = 0; i < 5000 && read_rc != 1; i++) sleep_ms(1);
    sleep_ms(30);
    CHECK(g_ei, 22, S3(234, S0(39), 1 << 29, USR1) == -3);
    CHECK(g_ei, 20, S3(234, S0(39), tid, USR1) == 0);
    for (int i = 0; i < 5000 && tidw[NT + 1]; i++) sleep_ms(1);
    if (tidw[NT + 1]) S3(1, pp[1], "x", 1); /* not woken: end it, and say so */
    join(NT + 1);
    CHECK(g_ei, 20, read_rc == -4);
    CHECK(g_ei, 21, hits1 == 1 && hit_tid == tid);
g_ei_end:;
}

/* started by the `#!` line of a file: argv = this program, "line two", the file, "one", "two" */
static char **args;
static int same(const char *a, const char *b) { while (*a && *a == *b) a++, b++; return *a == *b; }
static int script(const char *how)
{
    i64 f = args[2] ? S4(257, -100, args[2], 0, 0) : -1;
    char b[2] = { 0, 0 };
    return same(how, "line two") && f >= 0 && S3(0, f, b, 2) == 2 && b[0] == '#' && args[3] && same(args[3], "one") && args[4] && same(args[4], "two") && !args[5] ? 9 : 8;
}

/* the program execve starts: argv[1] = "fds": 60..67 closed and 70 open; "seven": exit 7 */
static int child(const char *how)
{
    if (same(how, "slow")) sleep_ms(400);
    if (how[0] == 's') return 7;
    if (how[0] == 'l') return script(how);
    for (int fd = 60; fd < 68; fd++) if (S2(72, fd, 1) != -9) return fd;
    return S2(72, 70, 1) == 0 ? 0 : 1;
}
static void execer(void *a)
{
    const char *av[3] = { self, a, 0 };
    S3(59, self, av, envp);
    S1(231, 99);
}

/* argv[1] = "texec": execve by the first thread, "uexec": by another, while threads wait for a word, run, read an empty pipe and sleep. The new
   program answers 7; 98: not all of them had begun, 99: execve came back */
static volatile int busy;
static void spinner(void *a) { (void)a; __atomic_add_fetch(&ran, 1, __ATOMIC_SEQ_CST); for (;;) busy++; }
static void stuck(void *a) { char b; (void)a; __atomic_add_fetch(&ran, 1, __ATOMIC_SEQ_CST); S3(0, pp[0], &b, 1); S1(231, 97); }
static void napper(void *a) { (void)a; __atomic_add_fetch(&ran, 1, __ATOMIC_SEQ_CST); sleep_ms(100000); S1(231, 96); }
static void exec_seven(void *a) { (void)a; execer("seven"); }
static void threads_exec(int other)
{
    static void (*const f[4])(void *) = { sleeper, spinner, stuck, napper };
    S2(293, pp, 0);
    for (int i = 0; i < 8; i++) thread(i, f[i & 3]);
    until(&ran, 8);
    if (ran < 8) S1(231, 98);
    if (!other) execer("seven");
    thread(8, exec_seven);
    sleep_ms(100000);
    S1(231, 95);
}

/* argv[1] = "spawn": a program of eight live threads starts others as a compiler is started: clone(VM|VFORK), clone3 of the same with
   CLEAR_SIGHAND (glibc's posix_spawn; without it where the kernel does not know it) and fork, each from the first thread and from another. The child
   calls execve after 100 ms, and its program ends with 7 after 400. Exit 7: every start came back before the new program ended, every status arrived by
   wait4, and the threads went on. Told apart from that: was the parent held until the execve (`held`), and was the memory one (`shared`). */
i64 kclone3(void *cl_args, u64 size, void (*fn)(void *), void *arg);
__asm__(
    ".globl kclone3\nkclone3:\n"
    "  mov %rcx, %r8\n  mov $435, %eax\n  syscall\n  test %rax, %rax\n  jz 2f\n  ret\n"
    "2:\n  xor %ebp, %ebp\n  mov %r8, %rdi\n  call *%rdx\n  xor %edi, %edi\n  mov $60, %eax\n  syscall\n  hlt\n");
#define VFORKED 0x4100UL
static volatile int near_exec, bad, n_held, n_shared, n_plain3;
static u64 now(int c);
static void late_exec(void *a) { sleep_ms(100); near_exec = 1; execer(a); }
static void start_one(int form)
{
    int st = -1;
    i64 pid;
    u64 t0 = now(1), ms;
    near_exec = 0;
    if (form == 0) pid = kclone(VFORKED | 17, stacks[NT + 2] + STK, 0, 0, 0, late_exec, "slow");
    else if (form == 1) {
        u64 ca[11] = { VFORKED | 0x100000000UL };
        ca[4] = 17;
        ca[5] = (u64)stacks[NT + 2];
        ca[6] = STK;
        pid = kclone3(ca, 88, late_exec, "slow");
        if (pid == -22 || pid == -38) {
            n_plain3++;
            ca[0] = VFORKED;
            pid = kclone3(ca, 88, late_exec, "slow");
        }
    } else {
        pid = S0(57);
        if (pid == 0) late_exec("slow");
    }
    ms = (now(1) - t0) / 1000000;
    if (form < 2) {
        n_held += ms >= 100;
        n_shared += near_exec;
    }
    if (pid <= 0) bad |= 1 << (form * 3);
    else if (ms >= 400) bad |= 2 << (form * 3);
    else if (S4(61, pid, &st, 0, 0) != pid || st != 7 << 8) bad |= 4 << (form * 3);
}
static void starter(void *a) { (void)a; for (int f = 0; f < 3; f++) start_one(f); }
static void spawns(void)
{
    static void (*const f[4])(void *) = { sleeper, spinner, stuck, napper };
    int was;
    S2(293, pp, 0);
    for (int i = 0; i < 8; i++) thread(i, f[i & 3]);
    until(&ran, 8);
    if (ran < 8) S1(231, 98);
    starter(0);
    thread(8, starter);
    join(8);
    was = busy;
    sleep_ms(50);
    if (busy == was) bad |= 512;
    for (int i = 0; i < 8; i++) if (!tidw[i]) bad |= 1024;
    gate = 1;
    fwake(&gate);
    join(0);
    join(4);
    out("spawn bad=");
    outn((u64)bad);
    out(" held=");
    outn((u64)n_held);
    out(" shared=");
    outn((u64)n_shared);
    out(" of 4 plain3=");
    outn((u64)n_plain3);
    out("\n");
    S1(231, bad ? 94 : 7);
}

static void t_cloexec(void)
{
    enum { CX = 02000000 };
    int p[2], s[2], keep[2], st = -1;
    char b[8];
    i64 pid, fds[8];
    CHECK(g_ce, 30, S2(293, p, CX) == 0 && S4(53, 1, 5 | CX, 0, s) == 0 && S2(293, keep, 0) == 0);
    fds[0] = S3(292, p[0], 60, CX);
    fds[1] = S3(292, p[1], 61, CX);
    fds[2] = S3(292, S2(290, 0, CX), 62, CX);
    fds[3] = S3(292, S1(291, CX), 63, CX);
    fds[4] = S3(292, S4(257, -100, self, CX, 0), 64, CX);
    fds[5] = S3(72, p[0], 1030, 65);
    fds[6] = S3(72, S4(257, -100, "/", CX | 0200000, 0), 1030, 66);
    fds[7] = S3(292, keep[0], 67, 0);
    CHECK(g_ce, 30, S3(72, 67, 2, 1) == 0 && S2(33, keep[1], 70) == 70);
    for (int i = 0; i < 8; i++) CHECK(g_ce, 30, fds[i] == 60 + i);
    pid = S0(57);
    if (pid == 0) execer("fds");
    S1(3, s[1]);
    CHECK(g_ce, 31, pid > 0 && sc6(45, s[0], (i64)b, 8, 0, 0, 0) == 0);
    CHECK(g_ce, 30, S4(61, pid, &st, 0, 0) == pid && st == 0);
    pid = kclone(0x4100 | 17, stacks[NT + 2] + STK, 0, 0, 0, execer, "seven");
    CHECK(g_ce, 32, pid > 0 && S4(61, pid, &st, 0, 0) == pid && st == 7 << 8);
g_ce_end:;
}

/* the times of `file` by each number that tells them: bit n set = the n-th of 4 5 6 262 262(fd) 332 332(fd) differs from `w`,
   six words, atime mtime ctime with nanoseconds; with `first` the first of them fills `w` */
static u64 tell(const char *file, i64 f, i64 *w, int first)
{
    u64 bad = 0;
    for (int n = 0; n < 7; n++) {
        i64 s[32] = { 0 }, t[6], r;
        r = n == 0 ? S2(4, file, s) : n == 1 ? S2(5, f, s) : n == 2 ? S2(6, file, s) : n == 3 ? S4(262, -100, file, s, 0)
          : n == 4 ? S4(262, f, "", s, 0x1000) : n == 5 ? sc6(332, -100, (i64)file, 0, 0x7ff, (i64)s, 0) : sc6(332, f, (i64)"", 0x1000, 0x7ff, (i64)s, 0);
        if (n < 5) for (int i = 0; i < 6; i++) t[i] = s[9 + i];
        else { t[0] = s[8]; t[1] = (u32)s[9]; t[2] = s[14]; t[3] = (u32)s[15]; t[4] = s[12]; t[5] = (u32)s[13]; }
        if (n == 0 && first) for (int i = 0; i < 6; i++) w[i] = t[i];
        if (r) bad |= 1UL << n;
        for (int i = 0; i < 6; i++) if (t[i] != w[i]) bad |= 1UL << n;
    }
    return bad;
}

static void t_mtime(const char *file)
{
    i64 a[18], b[18], x[32], y[32];
    i64 f = S4(257, -100, file, 0102, 0644);
    CHECK(g_mt, 40, f >= 0 && S3(1, f, "x", 1) == 1);
    CHECK(g_mt, 40, S2(5, f, a) == 0 && S2(4, file, b) == 0);
    CHECK(g_mt, 40, sc6(332, f, (i64)"", 0x1000, 0x7ff, (i64)x, 0) == 0 && sc6(332, -100, (i64)file, 0, 0x7ff, (i64)y, 0) == 0);
    CHECK(g_mt, 40, a[11] > 1700000000 && a[11] == b[11] && a[12] == b[12] && x[14] == a[11] && y[14] == a[11]);
    CHECK(g_mt, 41, S4(439, -100, file, 4, 0) == 0 && S4(439, -100, "no/such/file", 0, 0) == -2);
    {
        i64 w[6] = { 0 }, ts[4] = { 1700000001, 123456789, 1700000001, 123456789 }, tv[4] = { 1700000002, 250000, 1700000003, 750000 };
        i64 no[4] = { 1, 1000000, 1, 0 };
        u64 bad;
        S3(1, f, "y", 1);
        bad = tell(file, f, w, 1);
        CHECK(g_mt, 40, w[0] > 1700000000 && w[2] > 1700000000 && w[4] > 1700000000 && !(bad & 1));
        CHECK(g_mt, 42, !(bad & 2)); /* 5 */
        CHECK(g_mt, 43, !(bad & 4)); /* 6 */
        CHECK(g_mt, 44, !(bad & 030)); /* 262 */
        CHECK(g_mt, 45, !(bad & 0140)); /* 332 */
        /* a time set (as cargo does: by path, both the same) is told by all of them, to the nanosecond */
        CHECK(g_mt, 46, S4(280, -100, file, ts, 0) == 0 && S2(4, file, a) == 0);
        w[0] = w[2] = ts[0]; w[1] = w[3] = ts[1]; w[4] = a[13]; w[5] = a[14];
        CHECK(g_mt, 46, tell(file, f, w, 0) == 0);
        for (int n = 0; n < 2; n++) {
            CHECK(g_mt, 47 + n, (n ? S2(235, file, no) : S3(261, -100, file, no)) == -22);
            CHECK(g_mt, 47 + n, (n ? S2(235, file, tv) : S3(261, -100, file, tv)) == 0 && S2(4, file, a) == 0);
            w[0] = tv[0]; w[1] = 250000000; w[2] = tv[2]; w[3] = 750000000; w[4] = a[13]; w[5] = a[14];
            CHECK(g_mt, 47 + n, tell(file, f, w, 0) == 0);
            tv[0] += 10; tv[2] += 10;
        }
        /* cp -p and tar: by the descriptor, path NULL, a time long past */
        ts[0] = 1600000000; ts[1] = 5; ts[2] = 1500000000; ts[3] = 999999999;
        CHECK(g_mt, 49, S4(280, f, 0, ts, 0) == 0 && S2(4, file, a) == 0);
        for (int i = 0; i < 4; i++) w[i] = ts[i];
        w[4] = a[13]; w[5] = a[14];
        CHECK(g_mt, 49, tell(file, f, w, 0) == 0);
        CHECK(g_mt, 48, S2(235, file, 0) == 0 && S2(4, file, a) == 0 && a[11] > 1700000100);
    }
g_mt_end:
    S1(87, file);
}

static u64 now(int c);
static void t_dev(const char *file)
{
    static char two[512];
    int pfd[2];
    char b[8] = "abcdefg";
    i64 a[18], n = S4(257, -100, "/dev/null", 02 | 02000000, 0), z = S4(257, -100, "/dev/zero", 0, 0), f, g;
    u64 len = slen(file);
    CHECK(g_dv, 50, S1(22, pfd) == 0);
    CHECK(g_dv, 50, n >= 0 && S3(0, n, b, 8) == 0 && S3(1, n, b, 8) == 8);
    CHECK(g_dv, 50, S2(4, "/dev/null", a) == 0 && ((u32)a[3] & 0170000) == 0020000 && S2(5, n, a) == 0 && ((u32)a[3] & 0170000) == 0020000);
    CHECK(g_dv, 51, z >= 0 && S3(0, z, b, 8) == 8 && *(u64 *)b == 0);
    for (u64 i = 0; i < len && i < 500; i++) two[i] = file[i];
    two[len < 500 ? len : 500] = 'n';
    f = S4(257, -100, file, 01101, 0644);
    g = S4(257, -100, two, 01101, 0644);
    CHECK(g_dv, 52, f >= 0 && g >= 0 && S3(1, f, "old one", 7) == 7 && S3(1, g, "new", 3) == 3 && S1(3, f) == 0 && S1(3, g) == 0);
    CHECK(g_dv, 52, S2(82, two, file) == 0 && S2(4, file, a) == 0 && a[6] == 3 && S2(4, two, a) == -2);
    /* the folder's descriptor is an int: the upper half of the register says nothing */
    CHECK(g_dv, 54, S4(262, 0xffffff9cUL, "no-such-name", a, 0) == -2 && S4(257, 0xffffff9cUL, "no-such-name", 0, 0) == -2);
    CHECK(g_dv, 53, S2(4, file, a) == 0 && !((u32)a[3] & 0111) && S2(4, self, a) == 0 && ((u32)a[3] & 0111));
    {
        /* fcntl's record locks: mine is refused to a child, told to it, and gone when I give it up */
        struct { short type, whence; i64 start, len; int pid, pad; } l = { 1, 0, 100, 50, 0, 0 };
        i64 q, st = 0, me = S0(39);
        f = S4(257, -100, file, 02, 0);
        CHECK(g_dv, 58, f >= 0 && S3(72, f, 6, &l) == 0);
        q = S0(57);
        if (q == 0) {
            int bad = 0;
            l.start = 149; l.len = 1;
            if (S3(72, f, 6, &l) != -11) bad |= 1;
            if (S3(72, f, 5, &l) != 0 || l.type != 1 || l.pid != me || l.start != 100 || l.len != 50) bad |= 2;
            l.type = 1; l.whence = 0; l.start = 150; l.len = 0;
            if (S3(72, f, 6, &l) != 0) bad |= 4;
            l.start = 149; l.len = 1;
            S3(1, pfd[1], "r", 1);
            if (S3(72, f, 7, &l) != 0) bad |= 8;
            S1(231, bad);
        }
        S3(0, pfd[0], b, 1);
        sleep_ms(20);
        l.type = 2; l.start = 0; l.len = 0; l.whence = 0;
        CHECK(g_dv, 59, q > 0 && S3(72, f, 6, &l) == 0 && S4(61, q, &st, 0, 0) == q && (st & 0xffff) == 0);
        S1(3, f);
    }
    /* existence is answered before permission: a folder that is there is EEXIST, a name that is not is ENOENT */
    CHECK(g_dv, 60, S2(79, two, sizeof two) > 0 && S2(83, two, 0755) == -17 && S2(83, "/home", 0755) == -17 && S2(83, "/", 0755) == -17);
    CHECK(g_dv, 61, S3(2, "/home", 0100 | 0200, 0644) == -17 && S1(87, "/no-such-name") == -2 && S1(84, "/no-such-name") == -2 && S2(82, "/no-such-name", "/no-such-too") == -2);
    {
        /* what cannot be kept is refused and what is granted holds: limits, modes, owners; many arguments reach a program */
        static const char *many[2002];
        i64 lim[2], q, st = 1;
        CHECK(g_dv, 62, S4(302, 0, 7, 0, lim) == 0 && S4(302, 0, 7, lim, 0) == 0 && S2(160, 7, lim) == 0);
        CHECK(g_dv, 63, S2(90, file, 0644) == 0 && S2(4, file, a) == 0 && ((u32)a[3] & 0600) == 0600 && S3(92, file, -1, -1) == 0 && S3(92, "/no-such-name", 0, 0) == -2);
        for (n = 0; n < 2001; n++) many[n] = "0123456789abcdef";
        many[0] = self; many[1] = "args";
        q = S0(57);
        if (q == 0) { S3(59, self, many, envp); S1(231, 99); }
        CHECK(g_dv, 64, q > 0 && S4(61, q, &st, 0, 0) == q && (st & 0xffff) == (2001 & 0xff) << 8);
    }
    {
        /* no program changes a name under /dev. Asked on UnaOS only: as root on another system it would cost the device */
        static char un[400];
        S1(63, un);
        if (un[65] == 'u' && un[66] == 'n' && un[67] == 'a' && un[68] == 'o' && un[69] == 's' && !un[70]) {
            CHECK(g_dv, 65, S2(82, file, "/dev/null") == -13 && S2(4, file, a) == 0 && S2(82, "/dev/null", "/no-such-name") == -13 && S2(4, "/no-such-name", a) == -2);
            CHECK(g_dv, 65, S1(87, "/dev/null") == -13 && S1(84, "/dev/null") == -13 && S2(83, "/dev/null", 0755) == -17 && S2(83, "/dev/new", 0755) == -13);
            CHECK(g_dv, 65, S4(257, -100, "/dev/new", 0101, 0644) == -13 && S2(82, file, "/dev/new") == -13 && S2(4, "/dev/new", a) == -2);
            CHECK(g_dv, 65, S2(4, "/dev/null", a) == 0 && ((u32)a[3] & 0170000) == 0020000);
        }
    }
    {
        i64 z = S3(2, "/dev/zero", 0, 0), b, m;
        unsigned char v[8];
        b = sc6(9, 0, 16 * 4096, 0, 0x22, -1, 0); /* a free place */
        CHECK(g_dv, 66, z >= 0 && b > 0 && S2(11, b, 16 * 4096) == 0);
        CHECK(g_dv, 66, sc6(9, b, 4 * 4096, 3, 0x32, -1, 0) == b && sc6(9, b + 4 * 4096, 4 * 4096, 3, 0x32, -1, 0) == b + 4 * 4096);
        for (int i = 0; i < 8; i++) *(volatile char *)(b + i * 4096) = (char)(i + 1);
        CHECK(g_dv, 66, S2(11, b + 2 * 4096, 4 * 4096) == 0);
        for (int i = 0; i < 8; i++) CHECK(g_dv, 66, i > 1 && i < 6 ? S3(27, b + i * 4096, 4096, v) == -12 : *(volatile char *)(b + i * 4096) == i + 1);
        CHECK(g_dv, 66, S3(0, z, b + 3 * 4096, 1) == -14);
        CHECK(g_dv, 67, sc6(9, b + 2 * 4096, 4 * 4096, 3, 0x32, -1, 0) == b + 2 * 4096 && *(volatile char *)(b + 2 * 4096) == 0);
        CHECK(g_dv, 67, S3(10, b + 4 * 4096, 4 * 4096, 1) == 0 && S3(0, z, b + 7 * 4096, 1) == -14 && S3(0, z, b + 3 * 4096, 1) == 1);
        CHECK(g_dv, 67, *(volatile char *)(b + 7 * 4096) == 8 && S3(10, b + 4 * 4096, 4 * 4096, 3) == 0 && S3(0, z, b + 6 * 4096, 1) == 1);
        CHECK(g_dv, 67, *(volatile char *)(b + 6 * 4096) == 0 && *(volatile char *)(b + 7 * 4096) == 8 && *(volatile char *)b == 1);
        m = sc6(25, b + 7 * 4096, 4096, 2 * 4096, 1, 0, 0);
        CHECK(g_dv, 67, m > 0 && *(volatile char *)m == 8 && *(volatile char *)(m + 4096) == 0 && *(volatile char *)(b + 4096) == 2);
        CHECK(g_dv, 67, S2(11, m, 2 * 4096) == 0 && S2(11, b, 7 * 4096) == 0);
        static i64 at[3000];
        for (int i = 0; i < 3000; i++) {
            at[i] = sc6(9, 0, 4096, 3, 0x22, -1, 0);
            if (at[i] > 0) *(volatile int *)at[i] = i;
        }
        for (int i = 0; i < 3000; i += 2) if (at[i] <= 0 || S2(11, at[i], 4096)) at[1] = 0;
        for (int i = 1; i < 3000; i += 2) if (at[i] <= 0 || *(volatile int *)at[i] != i || S2(11, at[i], 4096)) at[1] = 0;
        CHECK(g_dv, 68, at[1] > 0);
        S1(3, z);
    }
g_dv_end:
    S1(87, file);
}

static int unaos(void)
{
    static char un[390];
    S1(63, un);
    return un[65] == 'u' && un[66] == 'n' && un[67] == 'a' && un[68] == 'o' && un[69] == 's' && !un[70];
}

static void t_ask(const char *file)
{
    static char buf[8];
    static i64 sb[18];
    i64 f = -1, pid, t[2], r[2], pi[1], b[8];
    int st = -1;
    int *pf = (int *)pi;
    const char *av[2] = { file, 0 };
    CHECK(g_as, 69, S2(293, pf, 0) == 0 && (f = S4(257, -100, file, 01102, 0644)) >= 0);
    CHECK(g_as, 69, S3(16, pf[0], 0x5413, b) == -25 && S3(16, pf[1], 0x5413, b) == -25 && S3(16, f, 0x5413, b) == -25);
    pid = S0(57);
    if (pid == 0) S1(231, S2(33, pf[0], 0) == 0 && S3(16, 0, 0x5413, b) == -25 ? 0 : 1);
    CHECK(g_as, 69, pid > 0 && S4(61, pid, &st, 0, 0) == pid && st == 0);
    t[0] = S3(324, 0, 0, 0);
    CHECK(g_as, 70, S0(24) == 0 && (t[0] >= 0 || t[0] == -38));
    for (int c = 0; c < 2; c++) {
        u64 a = now(c), z = a + 30000000;
        t[0] = (i64)(a / 1000000000) - 5; t[1] = 0;
        CHECK(g_as, 71, S4(230, c, 1, t, 0) == 0 && now(c) - a < 1000000000);
        t[0] = (i64)(z / 1000000000); t[1] = (i64)(z % 1000000000);
        CHECK(g_as, 71, S4(230, c, 1, t, 0) == 0 && now(c) >= z);
        t[0] = 0; t[1] = 5000001;
        a = now(1);
        CHECK(g_as, 71, S4(230, c, 0, t, 0) == 0 && now(1) - a >= 5000001);
    }
    CHECK(g_as, 71, S4(230, 99, 0, t, 0) == -22);
    t[1] = 1000000000;
    CHECK(g_as, 71, S4(230, 1, 0, t, 0) == -22 && S4(230, 1, 0, 8, 0) == -14);
    CHECK(g_as, 72, handle(USR1) == 0);
    pid = S0(57);
    if (pid == 0) { sleep_ms(100); S2(62, S0(110), USR1); S1(231, 0); }
    t[0] = 20; t[1] = 0; r[0] = r[1] = -1;
    CHECK(g_as, 72, pid > 0 && S4(230, 1, 0, t, r) == -4 && r[0] >= 10 && r[0] < 20 && r[1] >= 0 && r[1] < 1000000000);
    CHECK(g_as, 72, S4(61, pid, &st, 0, 0) == pid && st == 0);
    CHECK(g_as, 73, S3(1, f, "x", 1) == 1 && S1(3, f) == 0 && S2(90, file, 0644) == 0);
    CHECK(g_as, 73, S3(59, file, av, envp) == -13 && S3(59, "/", av, envp) == -13 && S2(21, file, 1) == -13);
    CHECK(g_as, 73, S2(21, file, 4) == 0 && S2(21, self, 1) == 0 && S2(21, "/", 1) == 0 && S2(21, file, 8) == -22);
    f = S4(257, -100, file, 01101, 0755);
    CHECK(g_as, 74, f >= 0 && S3(1, f, "#! ", 3) == 3 && S3(1, f, self, slen(self)) == (i64)slen(self) && S3(1, f, " \tline two \n", 12) == 12);
    CHECK(g_as, 75, S1(74, f) == 0 && S1(75, f) == 0 && S1(306, f) == 0 && S0(162) == 0 && S1(74, pf[0]) == -22 && S1(74, 99) == -9);
    CHECK(g_as, 74, S1(3, f) == 0 && S2(90, file, 0755) == 0 && S2(21, file, 1) == 0);
    pid = S0(57);
    if (pid == 0) { const char *w[4] = { "zero", "one", "two", 0 }; S3(59, file, w, envp); S1(231, 99); }
    CHECK(g_as, 74, pid > 0 && S4(61, pid, &st, 0, 0) == pid && st == 9 << 8);
    {
        char g[300];
        u64 n = slen(file);
        i64 o, m;
        for (u64 i = 0; i <= n; i++) g[i] = file[i];
        g[n] = '2'; g[n + 1] = 0;
        o = S4(257, -100, file, 01102, 0644);
        f = S4(257, -100, g, 01102, 0644);
        CHECK(g_as, 77, n < 290 && o >= 0 && f >= 0 && S3(1, o, "old", 3) == 3 && S3(1, f, "newer", 5) == 5);
        m = sc6(9, 0, 4096, 1, 2, o, 0);
        CHECK(g_as, 77, m > 0 && *(volatile char *)m == 'o' && S2(82, g, file) == 0 && S2(4, g, sb) == -2);
        CHECK(g_as, 77, S4(17, o, buf, 8, 0) == 3 && buf[0] == 'o' && *(volatile char *)(m + 2) == 'd' && S2(5, o, sb) == 0 && sb[6] == 3);
        CHECK(g_as, 77, S2(4, file, sb) == 0 && sb[6] == 5 && S4(18, o, "OLD", 3, 0) == 3 && S1(3, o) == 0 && S1(3, f) == 0);
        f = S3(2, file, 0, 0);
        CHECK(g_as, 77, f >= 0 && S4(17, f, buf, 8, 0) == 5 && buf[0] == 'n' && S1(3, f) == 0 && S2(11, m, 4096) == 0);
    }
    {
        char dir[300];
        u64 n = slen(file);
        while (n > 1 && file[n - 1] != '/') n--;
        for (u64 i = 0; i < n; i++) dir[i] = file[i];
        dir[n] = 0;
        f = S3(2, dir, 0200000, 0);
        CHECK(g_as, 78, f >= 0 && S1(74, f) == 0 && S1(75, f) == 0 && S1(306, f) == 0 && S1(3, f) == 0);
    }
    if (unaos()) CHECK(g_as, 76, S2(90, file, 0444) == -1);
g_as_end:
    S1(3, pf[0]);
    S1(3, pf[1]);
    S1(87, file);
}

static void t_clock(const char *file)
{
    i64 a[18], f = S4(257, -100, file, 01101, 0644), t[2];
    u64 m = now(1), w = now(0) / 1000000000;
    CHECK(g_ck, 55, f >= 0 && S3(1, f, "x", 1) == 1 && S2(5, f, a) == 0);
    CHECK(g_ck, 55, w > 1700000000 && a[11] + 2 >= (i64)w && a[11] <= (i64)w + 10);
    CHECK(g_ck, 56, now(1) >= m);
    CHECK(g_ck, 57, S2(228, 99, t) == -22);
g_ck_end:
    S1(87, file);
}

static u64 now(int c) { i64 t[2] = { 0, 0 }; S2(228, c, t); return (u64)t[0] * 1000000000 + (u64)t[1]; }

/* `tests linuxroom`. "hold <mib> <delay_ms> <mib_a_second> <stay_ms>": maps that much, waits, writes a word into every page (0 a second = at
 * once), stays, looks at every word again; exit 7, 12 = mmap refused, 13 = a word was not its own. "forks <mib>": four forks take a tenth, two, three and
 * six tenths of it side by side and stay a while; "room forks <code>*4" (137 = signal 9). "helpers <mib>": a program and four children that hold
 * that much each and work for 20 s; "room helpers <code>*4". */
#define PART (64UL << 20)
static u64 num(const char *a) { u64 v = 0; while (*a >= '0' && *a <= '9') v = v * 10 + (u64)(*a++ - '0'); return v; }
static int hold(u64 mib, u64 delay, u64 rate, u64 stay)
{
    static i64 at[1024];
    u64 parts = (mib + 63) / 64, done = 0;
    if (parts > 1024) return 14;
    for (u64 i = 0; i < parts; i++) if ((at[i] = sc6(9, 0, PART, 3, 0x22, -1, 0)) < 0) return 12;
    sleep_ms((i64)delay);
    for (u64 b = 0; b < mib << 20; b += 4096) {
        *(volatile u64 *)(at[b / PART] + (i64)(b % PART)) = b + 1;
        done += 4096;
        if (rate && done >= rate << 18) { sleep_ms(250); done = 0; }
    }
    sleep_ms((i64)stay);
    for (u64 b = 0; b < mib << 20; b += 4096) if (*(volatile u64 *)(at[b / PART] + (i64)(b % PART)) != b + 1) return 13;
    return 7;
}
static void four(const char *name, u64 mib, int same_size)
{
    static const int tenth[4] = { 1, 2, 3, 6 };
    i64 pid[4], st;
    for (int i = 0; i < 4; i++) {
        pid[i] = S0(57);
        if (pid[i] == 0) S1(231, same_size ? hold(mib, 0, 0, 20000) : hold(mib * (u64)tenth[i] / 10, 0, mib * (u64)tenth[i] / 100 + 1, 6000));
    }
    char l[48]; /* one write: the kernel's own words about memory come in between two */
    int n = 0;
    for (const char *w = "room "; *w; w++) l[n++] = *w;
    for (const char *w = name; *w; w++) l[n++] = *w;
    for (int i = 0; i < 4; i++) {
        st = 0;
        S4(61, pid[i], &st, 0, 0);
        u64 c = (u64)((st & 0x7f) ? 128 + (st & 0x7f) : st >> 8 & 0xff);
        l[n++] = ' ';
        if (c >= 100) l[n++] = (char)('0' + c / 100);
        if (c >= 10) l[n++] = (char)('0' + c / 10 % 10);
        l[n++] = (char)('0' + c % 10);
    }
    l[n++] = '\n'; l[n] = 0;
    out(l);
    S1(231, 7);
}

void cmain(u64 *sp)
{
    u64 t0, ns;
    self = (const char *)sp[1];
    envp = (char **)(sp + sp[0] + 2);
    args = (char **)(sp + 1);
    if (sp[0] > 1000 && ((const char *)sp[2])[0] == 'a') S1(231, sp[0] & 0xff);
    if (sp[0] > 1 && (S2(72, 70, 1) >= 0 || same((const char *)sp[2], "seven") || same((const char *)sp[2], "slow") || same((const char *)sp[2], "line two"))) S1(231, child((const char *)sp[2]));
    if (sp[0] > 1 && same((const char *)sp[2], "spawn")) spawns();
    if (sp[0] > 5 && same((const char *)sp[2], "hold")) S1(231, hold(num((char *)sp[3]), num((char *)sp[4]), num((char *)sp[5]), num((char *)sp[6])));
    if (sp[0] > 2 && same((const char *)sp[2], "forks")) four("forks", num((char *)sp[3]), 0);
    if (sp[0] > 2 && same((const char *)sp[2], "helpers")) four("helpers", num((char *)sp[3]), 1);
    if (sp[0] > 1 && same((const char *)sp[2], "texec")) threads_exec(0);
    if (sp[0] > 1 && same((const char *)sp[2], "uexec")) threads_exec(1);
    t_threads();
    t_sigmask();
    t_eintr();
    t_cloexec();
    if (sp[0] > 1) {
        t_mtime((const char *)sp[2]);
        t_dev((const char *)sp[2]);
        t_ask((const char *)sp[2]);
        t_clock((const char *)sp[2]);
    } else g_mt = g_dv = g_as = g_ck = first_fail = 40;
    t0 = now(1);
    for (int i = 0; i < 20000; i++) now(6);
    ns = (now(1) - t0) / 20000;
    out("syskat7 ");
    out(first_fail ? "fail" : "ok");
    out(" threads=");
    if (g_th) out("fail"); else outn(NT);
    verdict("sigmask", g_sm);
    verdict("eintr", g_ei);
    verdict("cloexec", g_ce);
    verdict("mtime", g_mt);
    verdict("dev", g_dv);
    verdict("ask", g_as);
    verdict("clock", g_ck);
    out(" clock_ns=");
    outn(ns);
    out(" checks=");
    outn((u64)checks);
    out("\n");
    S1(231, first_fail);
}
__asm__(".globl _start\n_start:\n  mov %rsp, %rdi\n  and $-16, %rsp\n  call cmain\n  hlt\n");
