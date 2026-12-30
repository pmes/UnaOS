// SPDX-License-Identifier: GPL-3.0-or-later
// LDSOMINI (SR2143): 200 pointers to relocate by DT_RELR: runs longer than one bitmap word (63 places), and a gap in the middle.
int relr_words[200];
extern int *relr_table[];
__asm__(".hidden relr_table\n.data\n.p2align 3\nrelr_table:\n.set i, 0\n.rept 200\n .if i == 100\n .quad 7\n .else\n .quad relr_words + 4*i\n .endif\n .set i, i+1\n.endr\n.text\n");
int relr_right(void) {
    int n = 0;
    for (int i = 0; i < 200; i++) n += i == 100 ? relr_table[i] == (int *)7 : relr_table[i] == &relr_words[i];
    return n;
}
