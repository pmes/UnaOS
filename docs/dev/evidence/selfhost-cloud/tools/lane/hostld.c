// hostld: what `cc` does for a rustc link and no more: the C start files for a program, none for a shared object, then rust-lld.
#include <string.h>
#include <unistd.h>
#define G "/usr/lib/x86_64-linux-gnu/"
int main(int c, char **v) {
    static char *a[4096];
    int n = 0, so = 0, i;
    for (i = 1; i < c; i++) so |= !strcmp(v[i], "-shared");
    a[n++] = RL; a[n++] = "-flavor"; a[n++] = "gnu";
    if (!so) { a[n++] = "-dynamic-linker"; a[n++] = "/lib64/ld-linux-x86-64.so.2"; a[n++] = G "Scrt1.o"; }
    a[n++] = G "crti.o";
    for (i = 1; i < c && n < 4090; i++) { if (!strcmp(v[i], "-flavor")) i++; else a[n++] = v[i]; }
    a[n++] = "-L" G; a[n++] = "-L/usr/lib/gcc/x86_64-linux-gnu/13"; a[n++] = G "crtn.o"; a[n] = 0;
    execv(RL, a);
    return 127;
}
