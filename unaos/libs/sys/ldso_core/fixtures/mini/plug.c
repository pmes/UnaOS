// SPDX-License-Identifier: GPL-3.0-or-later
// LDSOMINI (SR2138, SR2139): the object the probe dlopens, built several ways by build.sh.
int writable(void *);
#ifndef MODEL
#define MODEL "global-dynamic"
#endif
#ifndef BIG
#define BIG 8
#endif
#ifndef ALIGN
#define ALIGN 8
#endif
static int other = 1;
__thread int plug_tls __attribute__((tls_model(MODEL), aligned(ALIGN))) = 5;
__thread int *plug_tls_ptr __attribute__((tls_model(MODEL))) = &other;       /* a relocation inside the initial image */
__thread char plug_big[BIG] __attribute__((tls_model(MODEL))) = { 1, [BIG - 1] = 6 };

int *const volatile plug_relro = &other;                                     /* .data.rel.ro */
int plug_data = 1;
extern unsigned long _GLOBAL_OFFSET_TABLE_[] __attribute__((visibility("hidden")));
static int ctor_saw = -1;

__attribute__((constructor)) static void ctor(void) { ctor_saw = writable((void *)&plug_relro); }
int plug_ctor_saw(void) { return ctor_saw; }                                  /* could the constructor store into RELRO? */
int *plug_addr(void) { return &plug_tls; }
char *plug_end(void) { return &plug_big[BIG - 1]; }                            /* the far end of the block */
int plug_ptr_ok(void) { return plug_tls_ptr == &other; }
int plug_big_ok(void) { return plug_big[0] == 1 && plug_big[BIG - 1] == 6; }
void *plug_relro_addr(void) { return (void *)&plug_relro; }
void *plug_data_addr(void) { return &plug_data; }
void *plug_gotplt_addr(void) { return _GLOBAL_OFFSET_TABLE_; }
