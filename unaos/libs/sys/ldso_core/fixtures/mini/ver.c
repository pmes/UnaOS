// SPDX-License-Identifier: GPL-3.0-or-later
// LDSOMINI (SR2142): one name in two versions. `old` is not the default, so only a reference that names VER_1 may have it, and the object
// itself makes one, through its PLT, as libgcc_s.so.1 does with __cpu_indicator_init@GCC_4.8.0.
int ver_old(void) { return 1; }
int ver_new(void) { return 2; }
__asm__(".symver ver_old, ver@VER_1, remove\n.symver ver_new, ver@@VER_2, remove\n");   /* `remove`: the call below is to ver@VER_1 too */
__asm__(".globl ver_inside\n.type ver_inside,@function\nver_inside: jmp ver_old@PLT\n");           /* in C the call would be inlined */
