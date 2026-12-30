// The stand-in root's /lib/ld-musl-x86_64.so.1: starts the program the kernel mapped through ldrun (the host twin of the kernel's loader).
static long sc(long n, long a, long b, long c) { long r; __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c) : "rcx", "r11", "memory"); return r; }
__attribute__((used)) static void go(long *sp) {
    static char *v[65536];
    long c = sp[0], i, n = 0; char **a = (char **)(sp + 1), **e = a + c + 1, **x = e;
    char *fn = a[0];
    while (*x) x++;
    for (long *u = (long *)(x + 1); u[0]; u += 2) if (u[0] == 31) fn = (char *)u[1];
    v[n++] = "/lib/run/ldrun"; v[n++] = "-L"; v[n++] = "/lib/dyn"; v[n++] = fn;
    for (i = 1; i < c && n < 65530; i++) v[n++] = a[i];
    v[n] = 0; sc(59, (long)v[0], (long)v, (long)e); sc(60, 126, 0, 0);
}
__attribute__((naked)) void _start(void) { __asm__("mov %rsp, %rdi; and $-16, %rsp; call go"); }
