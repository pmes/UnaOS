// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// LDSOGNU (SR2145): what of glibc's STATIC libc.a cannot go into a shared object, written again for the test. malloc.o,
// cxa_thread_atexit_impl.o and inet_ntoa.o use the local-exec TLS model; dl-reloc-static-pie.o would relocate the library a second time;
// _dl_find_object knows only a static program. A plain locked allocator is enough: rustc brings its own.
#define _GNU_SOURCE
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include <errno.h>
#include <stdio.h>
#include <sys/mman.h>
#include <netinet/in.h>
typedef struct H { size_t n; struct H *next; } H;             /* n = usable bytes; the block follows */
static int lk; static H *bin[48]; static char *cur, *end;
static void L(void) { while (__atomic_exchange_n(&lk, 1, 2)) __asm__("pause"); }
static void U(void) { __atomic_store_n(&lk, 0, 3); }
static int cls(size_t n) { int c = 0; size_t s = 32; while (s < n) { s = (c & 1) ? s / 3 * 4 : s / 2 * 3; c++; } return c; }
static size_t size_of(int c) { size_t s = 32; for (int k = 0; k < c; k++) s = (k & 1) ? s / 3 * 4 : s / 2 * 3; return s; }
void *malloc(size_t n) {
    if (n > PTRDIFF_MAX - 65536) { errno = ENOMEM; return 0; }
    if (n > (1 << 18)) {
        size_t t = (n + 16 + 4095) & ~4095ul;
        H *h = mmap(0, t, 3, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        if (h == MAP_FAILED) { errno = ENOMEM; return 0; }
        h->n = t - 16; return h + 1;
    }
    int c = cls(n); L();
    H *h = bin[c];
    if (h) bin[c] = h->next;
    else {
        size_t t = ((size_of(c) + 15) & ~15ul) + 16;
        if ((size_t)(end - cur) < t) { cur = mmap(0, 4 << 20, 3, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0); if (cur == MAP_FAILED) { cur = end = 0; U(); errno = ENOMEM; return 0; } end = cur + (4 << 20); }
        h = (H *)cur; cur += t; h->n = t - 16;
    }
    U(); return h + 1;
}
/* An aligned block: the 16 bytes before it say n = 1 and where the real one is. */
static H *real(void *p) { H *h = (H *)p - 1; return h->n == 1 ? (H *)h->next - 1 : h; }
void free(void *p) {
    if (!p) return;
    H *h = real(p);
    if (h->n > (1 << 18) + 65536) { munmap(h, h->n + 16); return; }
    int c = cls(h->n), k = c; while (k && ((size_of(k) + 15) & ~15ul) > h->n) k--;
    L(); h->next = bin[k]; bin[k] = h; U();
}
size_t malloc_usable_size(void *p) { if (!p) return 0; H *h = real(p); return h->n - ((char *)p - (char *)(h + 1)); }
void *calloc(size_t a, size_t b) { size_t n; if (__builtin_mul_overflow(a, b, &n)) { errno = ENOMEM; return 0; } void *p = malloc(n); if (p) memset(p, 0, n); return p; }
void *realloc(void *p, size_t n) {
    if (!p) return malloc(n);
    size_t o = malloc_usable_size(p); if (n <= o && n > o / 4) return p;
    void *q = malloc(n); if (q) { memcpy(q, p, n < o ? n : o); free(p); } return q;
}
void *memalign(size_t a, size_t n) {
    if (a <= 16) return malloc(n);
    char *b = malloc(n + a + 16); if (!b) return 0;
    char *r = (char *)(((uintptr_t)b + 16 + a - 1) & ~(a - 1)); H *h = (H *)r - 1; h->n = 1; h->next = (H *)b; return r;
}
void *aligned_alloc(size_t a, size_t n) { return memalign(a, n); }
int posix_memalign(void **o, size_t a, size_t n) { void *p = memalign(a, n); if (!p) return ENOMEM; *o = p; return 0; }
void *valloc(size_t n) { return memalign(4096, n); }
#define A(x, y) __typeof__(y) x __attribute__((alias(#y)))
A(__libc_malloc, malloc); A(__malloc, malloc); A(__libc_free, free); A(__free, free); A(__libc_calloc, calloc); A(__calloc, calloc); A(__libc_realloc, realloc); A(__realloc, realloc);
A(__libc_memalign, memalign); A(__memalign, memalign); A(__posix_memalign, posix_memalign); A(__malloc_usable_size, malloc_usable_size);
int mallopt(int a, int b) { (void)a; (void)b; return 1; } A(__libc_mallopt, mallopt);
int malloc_trim(size_t n) { (void)n; return 0; }
void __malloc_fork_lock_parent(void) { L(); } void __malloc_fork_unlock_parent(void) { U(); } void __malloc_fork_unlock_child(void) { U(); }
void __malloc_arena_thread_freeres(void) {}
void *__glibc_morecore(ptrdiff_t n) { (void)n; return 0; }
struct D { void (*f)(void *); void *o; struct D *next; };
static __thread struct D *dl;
int __cxa_thread_atexit_impl(void (*f)(void *), void *o, void *h) { (void)h; struct D *d = malloc(sizeof *d); d->f = f; d->o = o; d->next = dl; dl = d; return 0; }
void __call_tls_dtors(void) { while (dl) { struct D *d = dl; dl = d->next; d->f(d->o); free(d); } }
char *inet_ntoa(struct in_addr i) { static char b[18]; unsigned char *c = (void *)&i; snprintf(b, 18, "%d.%d.%d.%d", c[0], c[1], c[2], c[3]); return b; }
__asm__(".hidden _start\n.globl _start\n_start: hlt\n");
#include <malloc.h>
#include <sys/stat.h>
struct mallinfo mallinfo(void) { struct mallinfo m; memset(&m, 0, sizeof m); return m; }
int __xmknod(int v, const char *p, mode_t m, dev_t *d) { (void)v; return mknod(p, m, *d); }
void _dl_relocate_static_pie(void) {}
#include <link.h>
#include <dlfcn.h>
// The unwinder's question. The loader answers dl_iterate_phdr for every object; libc.a's own table has the program only.
static int one(struct dl_phdr_info *i, size_t z, void *d) {
    unsigned long *q = d, lo = ~0ul, hi = 0, eh = 0;
    for (int k = 0; k < i->dlpi_phnum; k++) {
        const ElfW(Phdr) *p = &i->dlpi_phdr[k]; unsigned long a = i->dlpi_addr + p->p_vaddr;
        if (p->p_type == PT_LOAD) { if (a < lo) lo = a; if (a + p->p_memsz > hi) hi = a + p->p_memsz; }
        if (p->p_type == PT_GNU_EH_FRAME) eh = a;
    }
    if (q[0] < lo || q[0] >= hi || !eh) return 0;
    q[1] = lo; q[2] = hi; q[3] = eh; return 1;
}
int _dl_find_object(void *pc, struct dl_find_object *r) {
    unsigned long q[4] = { (unsigned long)pc };
    if (!dl_iterate_phdr(one, q)) return -1;
    memset(r, 0, sizeof *r); r->dlfo_map_start = (void *)q[1]; r->dlfo_map_end = (void *)q[2]; r->dlfo_eh_frame = (void *)q[3]; return 0;
}
