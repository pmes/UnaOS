// SPDX-License-Identifier: GPL-3.0-or-later
// LDSOMINI (SR2141): indirect functions, by each road a slot can be filled. The resolver reads a word that is itself relocated.
static int ran = 40;
static int *const volatile where = &ran;                /* RELATIVE, in RELRO */
static int body(void) { return *where + 2; }
static int (*choose(void))(void) { ++*where; return body; }
int ifn_pick(void) __attribute__((ifunc("choose")));                          /* others reach it by JUMP_SLOT, GLOB_DAT, 64 */
__attribute__((visibility("hidden"))) int mine(void) __attribute__((ifunc("choose")));   /* IRELATIVE */
int ifn_own(void) { return mine(); }
int ifn_ran(void) { return ran - 40; }                  /* how often the resolver was asked */
