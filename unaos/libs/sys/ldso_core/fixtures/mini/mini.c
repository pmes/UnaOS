// SPDX-License-Identifier: GPL-3.0-or-later
// LDSOMINI (SR2137): the executable over libmini. argv[1] names the case; each prints what it saw.
void put(const char *);
void putnum(const char *, long);
struct dl_phdr_info { unsigned long addr; const char *name; const unsigned *phdr; unsigned short phnum; };
int dl_iterate_phdr(int (*)(struct dl_phdr_info *, unsigned long, void *), void *);

static int is(const char *a, const char *b) { while (*a && *a == *b) a++, b++; return *a == *b; }
static __thread int exe_tls = 3;

static int loads(struct dl_phdr_info *i, unsigned long sz, void *d) {
    (void)sz;
    for (int k = 0; k < i->phnum; k++) *(int *)d += i->phdr[k * 14] == 1;
    return 1;                                                                 /* the executable's record only */
}

int main(int argc, char **argv) {
    const char *c = argc > 1 ? argv[1] : "hello";
    if (is(c, "hello")) { putnum("exe_tls", exe_tls); return 0; }
    if (is(c, "phdr")) { int n = 0; dl_iterate_phdr(loads, &n); putnum("exe_loads", n); return 0; }
    put("no such case\n");
    return 2;
}

__asm__(".globl _start\n_start: xor %ebp,%ebp\n mov %rdx,%r9\n pop %rsi\n mov %rsp,%rdx\n and $-16,%rsp\n lea main(%rip),%rdi\n"
        " call *__libc_start_main@GOTPCREL(%rip)\n hlt\n");
