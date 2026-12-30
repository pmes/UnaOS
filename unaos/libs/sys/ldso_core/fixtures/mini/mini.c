// SPDX-License-Identifier: GPL-3.0-or-later
// LDSOMINI (SR2137..): the executable over libmini. argv[1] names the case; each prints what it saw.
typedef unsigned long u64;
long sys6(long, long, long, long, long, long, long);
void put(const char *);
void putnum(const char *, long);
int writable(void *);
void wait_while(volatile int *, int);
void set_to(volatile int *, int);
void thread(void (*)(void *), void *, volatile int *);
void *dlopen(const char *, int);
void *dlsym(void *, const char *);
char *dlerror(void);
struct dl_phdr_info { u64 addr; const char *name; const unsigned *phdr; unsigned short phnum; };
int dl_iterate_phdr(int (*)(struct dl_phdr_info *, u64, void *), void *);
extern u64 at_base;
int ifn_pick(void), ifn_own(void), ifn_ran(void);
int ver(void), ver_inside(void);

static int is(const char *a, const char *b) { while (*a && *a == *b) a++, b++; return *a == *b; }
static int word = 1;
static __thread int exe_tls = 3;
static __thread int *exe_tls_ptr = &word;
static int *const volatile relro = &word;
static int (*volatile pick_ptr)(void) = ifn_pick;                                      /* R_X86_64_64 */

static int loads(struct dl_phdr_info *i, u64 sz, void *d) {
    (void)sz;
    for (int k = 0; k < i->phnum; k++) *(int *)d += i->phdr[k * 14] == 1;
    return 1;                                                                 /* the executable's record only */
}

static void *open_(const char *so) {
    void *h = dlopen(so, 2);
    if (!h) { put(dlerror()); put("\n"); }
    return h;
}
static long call(void *h, const char *f) { return ((long (*)(void))dlsym(h, f))(); }
static void relro_of(void *h) {
    putnum("ctor_could_write", (int)call(h, "plug_ctor_saw"));
    putnum("data", writable((void *)call(h, "plug_data_addr")));
    putnum("relro", writable((void *)call(h, "plug_relro_addr")));
    putnum("gotplt", writable((void *)call(h, "plug_gotplt_addr")));
}
static u64 data_page(int slot) { return *(u64 *)(at_base + 4096 + slot); }

static int *(*addr)(void);
static volatile int go, alive[2];
static void reader(void *who) {                                               /* a thread that reads, writes and reads the object's TLS */
    if (who) wait_while(&go, 0);
    int first = *addr();
    *addr() = 9;
    putnum(who ? "older thread" : "younger thread", first);
    putnum("its own write", *addr());
}

/* A signal handler that uses the block while the thread is filling it for the first time: `armed` is set right before that first use,
 * so the next signal lands in the copy or behind it.
 * Every write of the handler, at either end of the block, must still be there afterwards. */
static volatile int spam_tid, spam_on = 1, lost, landed;
static __thread volatile int armed, handled;
static char *(*end)(void);
static u64 end_off;                                                           /* the far end's distance below tp: the same in every thread */
static u64 tp(void) { u64 t; __asm__("mov %%fs:0,%0" : "=r"(t)); return t; }
static void on_signal(int s) { (void)s; if (armed) { handled++; ++*addr(); ++*end(); } }
__asm__("restorer: mov $15,%eax\n syscall\n");
void restorer(void);
static void spammer(void *pid) { while (spam_on) if (spam_tid) sys6(234, (long)pid, spam_tid, 10, 0, 0, 0); }
static void first_use(void *x) {
    (void)x;
    /* The block is still all zero. Its pages are given back, so that the copy faults on each: a signal is delivered at a fault. */
    u64 hi = (tp() - end_off) & ~4095ul, lo = (tp() - end_off - 16000 + 4096) & ~4095ul;
    sys6(28, lo, hi - lo, 4, 0, 0, 0);
    spam_tid = sys6(186, 0, 0, 0, 0, 0, 0);
    for (volatile int k = 0; k < 20000; k++) ;
    armed = 1;
    (void)*(volatile int *)addr();
    for (volatile int k = 0; k < 20000; k++) ;
    spam_tid = 0;
    u64 all = ~0ul;
    sys6(14, 0, (long)&all, 0, 8, 0, 0);
    if (*addr() != 5 + handled || *end() != (char)(6 + handled)) lost++;
    landed += handled != 0;
}

int main(int argc, char **argv) {
    const char *c = argc > 1 ? argv[1] : "hello", *so = argc > 2 ? argv[2] : "plug.so";
    if (is(c, "hello")) { putnum("exe_tls", exe_tls); putnum("pointer", exe_tls_ptr == &word); return 0; }
    if (is(c, "phdr")) { int n = 0; dl_iterate_phdr(loads, &n); putnum("exe_loads", n); return 0; }
    if (is(c, "relro")) {                                                     /* the executable, and libmini behind it */
        putnum("data", writable(&word));
        putnum("relro", writable((void *)&relro));
        putnum("record", writable((void *)data_page(0x70)));
        putnum("constructors", writable((void *)data_page(0x10)));
        return 0;
    }
    if (is(c, "versions")) { putnum("from outside", ver()); putnum("from inside", ver_inside()); return 0; }
    if (is(c, "ifunc")) {
        int asked = ifn_ran();                                                /* before main: the slots were filled by then */
        putnum("asked", asked);
        putnum("call", ifn_pick() == 42 + asked);
        putnum("pointer", pick_ptr() == 42 + asked);
        putnum("its own", ifn_own() == 42 + asked);
        int (*p)(void) = (int (*)(void))dlsym(0, "ifn_pick");
        putnum("dlsym", p && p() == 43 + asked);                              /* asked once more */
        return 0;
    }
    if (is(c, "relr")) {
        void *h = open_("relr.so");
        if (!h) return 1;
        putnum("right", (int)call(h, "relr_right"));
        return 0;
    }
    if (is(c, "store")) {
        void *volatile a = &word, *volatile b = (void *)&relro;               /* the compiler does not see that the second is const */
        *(volatile int *)a = 2; put("ordinary store done\n");
        *(volatile u64 *)b = 0; put("RELRO store done\n");
        return 0;
    }
    if (is(c, "relro-dl")) {
        void *h = open_(so);
        if (!h) return 1;
        relro_of(h);
        putnum("record", writable((void *)data_page(0x70)));
        u64 was = data_page(0x70);
        if (!(h = open_("plug2.so"))) return 1;                               /* another dlopen takes nothing back */
        put("after another dlopen\n");
        putnum("record", writable((void *)was));
        putnum("relro of the first", writable((void *)call(dlopen(so, 2), "plug_relro_addr")));
        putnum("relro of the program", writable((void *)&relro));
        return 0;
    }
    if (is(c, "tls")) {
        thread(reader, (void *)1, &alive[1]);                                 /* runs before the dlopen */
        void *h = open_(so);
        if (!h) { putnum("again", dlopen(so, 2) != 0); return 1; }
        addr = (int *(*)(void))dlsym(h, "plug_addr");
        set_to(&go, 1); wait_while(&alive[1], 1);
        thread(reader, 0, &alive[0]); wait_while(&alive[0], 1);
        putnum("caller", *addr());
        putnum("pointer", (int)call(h, "plug_ptr_ok"));
        putnum("rest of the block", (int)call(h, "plug_big_ok"));
        return 0;
    }
    if (is(c, "tls-alone")) {                                                 /* no other thread when it is loaded, one afterwards */
        void *h = open_(so);
        if (!h) return 1;
        addr = (int *(*)(void))dlsym(h, "plug_addr");
        putnum("caller", *addr());
        thread(reader, 0, &alive[0]); wait_while(&alive[0], 1);
        return 0;
    }
    if (is(c, "tls-signal")) {                                                /* a handler that uses the block while a thread first fills it */
        struct { void *h; u64 fl; void *r; u64 mask; } sa = { on_signal, 0x04000000, restorer, 0 };
        sys6(13, 10, (long)&sa, 0, 8, 0, 0);
        void *h = open_(so);
        if (!h) return 1;
        addr = (int *(*)(void))dlsym(h, "plug_addr");
        end = (char *(*)(void))dlsym(h, "plug_end");
        end_off = tp() - (u64)end();
        thread(spammer, (void *)sys6(39, 0, 0, 0, 0, 0, 0), &alive[1]);
        for (int k = 0; k < 500; k++) { thread(first_use, 0, &alive[0]); wait_while(&alive[0], 1); }
        spam_on = 0; wait_while(&alive[1], 1);
        putnum("threads that lost a write", lost);
        putnum("threads the handler ran in", landed);
        return 0;
    }
    put("no such case\n");
    return 2;
}

__asm__(".globl _start\n_start: xor %ebp,%ebp\n mov %rdx,%r9\n pop %rsi\n mov %rsp,%rdx\n and $-16,%rsp\n lea main(%rip),%rdi\n"
        " call *__libc_start_main@GOTPCREL(%rip)\n hlt\n");
