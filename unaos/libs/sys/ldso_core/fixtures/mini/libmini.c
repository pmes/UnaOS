// SPDX-License-Identifier: GPL-3.0-or-later
// LDSOMINI (SR2137): a libc of one page for the loader's own tests, so they run where no musl target is installed. It does what the
// loader asks of any static libc's start-up: read the ONE PT_TLS from AT_PHDR, build the thread's block below tp, call main.
// Threads are raw clone(2). The dl* names are weak stubs, as musl's libc.a has them: the loader's own table comes first.
typedef unsigned long u64;
#define EXPORT __attribute__((visibility("default")))

EXPORT long sys6(long n, long a, long b, long c, long d, long e, long f) {
    long r;
    register long r10 __asm__("r10") = d, r8 __asm__("r8") = e, r9 __asm__("r9") = f;
    __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c), "r"(r10), "r"(r8), "r"(r9) : "rcx", "r11", "memory");
    return r;
}
void *memcpy(void *d, const void *s, u64 n) { void *r = d; __asm__ volatile("rep movsb" : "+D"(d), "+S"(s), "+c"(n) : : "memory"); return r; }
void *memset(void *d, int v, u64 n) { void *r = d; __asm__ volatile("rep stosb" : "+D"(d), "+c"(n) : "a"(v) : "memory"); return r; }

EXPORT void put(const char *s) { u64 n = 0; while (s[n]) n++; sys6(1, 1, (long)s, n, 0, 0, 0); }
EXPORT void putnum(const char *name, long v) {
    char b[24]; int i = 23, neg = v < 0; b[i] = 0;
    u64 u = neg ? -v : v;
    do b[--i] = '0' + u % 10; while (u /= 10);
    if (neg) b[--i] = '-';
    put(name); put("="); put(b + i); put("\n");
}

/* Would a store at `a` be let through? The kernel puts the word's own value back, or answers EFAULT; nobody is killed. */
EXPORT int writable(void *a) {
    int fd[2]; u64 w = *(u64 *)a;
    sys6(22, (long)fd, 0, 0, 0, 0, 0);
    sys6(1, fd[1], (long)&w, 8, 0, 0, 0);
    long r = sys6(0, fd[0], (long)a, 8, 0, 0, 0);
    sys6(3, fd[0], 0, 0, 0, 0, 0); sys6(3, fd[1], 0, 0, 0, 0, 0);
    return r == 8;
}

EXPORT u64 at_base;                                    /* AT_BASE: the loader's trampoline; its data page follows */
static u64 tls_image, tls_file, tls_mem;               /* the one PT_TLS the loader presents */
static void (*at_exit_fn)(void);
EXPORT int atexit(void (*f)(void)) { at_exit_fn = f; return 0; }

static u64 new_tp(void) {                              /* variant II: the block ends at tp, whose word 0 is tp itself */
    u64 span = (tls_mem + 4096 + 8191) & ~4095ul;
    u64 at = sys6(9, 0, span, 3, 0x22, -1, 0), tp = at + span - 4096;
    memcpy((void *)(tp - tls_mem), (void *)tls_image, tls_file);
    *(u64 *)tp = tp;
    return tp;
}

EXPORT int __libc_start_main(int (*main)(int, char **, char **), int argc, char **argv) {
    char **envp = argv + argc + 1, **p = envp;
    while (*p) p++;
    u64 *aux = (u64 *)(p + 1), phdr = 0, phnum = 0;
    for (; aux[0]; aux += 2) { if (aux[0] == 3) phdr = aux[1]; if (aux[0] == 5) phnum = aux[1]; if (aux[0] == 7) at_base = aux[1]; }
    for (u64 i = 0; i < phnum; i++) {
        u64 *h = (u64 *)(phdr + i * 56);
        if ((unsigned)h[0] == 7) { tls_image = h[2]; tls_file = h[4]; tls_mem = h[5]; }
    }
    sys6(158, 0x1002, new_tp(), 0, 0, 0, 0);
    int r = main(argc, argv, envp);
    if (at_exit_fn) at_exit_fn();
    sys6(231, r, 0, 0, 0, 0, 0);
    return 0;
}

EXPORT void wait_while(volatile int *w, int v) { while (*w == v) sys6(202, (long)w, 0, v, 0, 0, 0); }
EXPORT void set_to(volatile int *w, int v) { *w = v; sys6(202, (long)w, 1, 64, 0, 0, 0); }

/* Start a thread; `*alive` becomes 0 when it has ended. */
EXPORT void thread(void (*fn)(void *), void *arg, volatile int *alive) {
    u64 st = sys6(9, 0, 65536, 3, 0x22, -1, 0) + 65536 - 32;
    ((u64 *)st)[0] = (u64)fn; ((u64 *)st)[1] = (u64)arg;
    *alive = 1;
    register long r10 __asm__("r10") = (long)alive, r8 __asm__("r8") = new_tp();
    long r;
    /* VM FS FILES SIGHAND THREAD SYSVSEM SETTLS CHILD_CLEARTID */
    __asm__ volatile("syscall\n test %%rax,%%rax\n jnz 1f\n xor %%ebp,%%ebp\n pop %%rax\n pop %%rdi\n call *%%rax\n"
                     " mov $60,%%eax\n xor %%edi,%%edi\n syscall\n1:"
                     : "=a"(r) : "a"(56l), "D"(0x2d0f00l), "S"(st), "d"(0l), "r"(r10), "r"(r8) : "rcx", "r11", "memory");
}

__attribute__((weak)) EXPORT void *dlopen(const char *p, int f) { (void)p; (void)f; return 0; }
__attribute__((weak)) EXPORT void *dlsym(void *h, const char *n) { (void)h; (void)n; return 0; }
__attribute__((weak)) EXPORT char *dlerror(void) { return "stub"; }
__attribute__((weak)) EXPORT int dl_iterate_phdr(void *f, void *d) { (void)f; (void)d; return 0; }
