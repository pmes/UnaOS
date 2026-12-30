// launch: what a musl loader at /lib/ld-musl-x86_64.so.1 would do for one program: execve(RUN, {RUN, -L, DYN, REAL, args...}). Static, no libc.
// RUN is a hard link of ldrun that bears the program's own name, so /proc/self/exe ends in the right word.
static long sc(long n, long a, long b, long c) { long r; __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c) : "rcx", "r11", "memory"); return r; }
__attribute__((used)) static void go(long *sp) {
    static char *v[65536];
    long c = sp[0], i, n = 0; char **a = (char **)(sp + 1), **e = a + c + 1;
    v[n++] = RUN; v[n++] = "-L"; v[n++] = DYN; v[n++] = REAL;
    for (i = 1; i < c && n < 65530; i++) v[n++] = a[i];
    v[n] = 0; sc(59, (long)RUN, (long)v, (long)e); sc(60, 126, 0, 0);
}
__attribute__((naked)) void _start(void) { __asm__("mov %rsp, %rdi; and $-16, %rsp; call go"); }
