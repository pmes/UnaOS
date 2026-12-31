/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* The tables for exceptions, looked for as LLVM's libunwind does it: with
 * dl_iterate_phdr, the segment PT_GNU_EH_FRAME, and its table searched for an
 * address. As hello.c: PASS or FAIL, and the number of FAIL lines is the exit
 * code. It is built at a fixed address and as a static PIE, which is not where
 * it was linked.
 */
#include <elf.h>
#include <link.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int failed;

static void check(int ok, const char *what) {
  printf("%s  %s\n", ok ? "PASS" : "FAIL", what);
  failed += !ok;
}

struct program {
  int objects;
  uintptr_t base, start, end; /* start and end of what is loaded */
  const unsigned char *header;
  size_t header_size;
};

/* Whether `address` is in a loaded segment of the object. */
static int is_loaded(const struct dl_phdr_info *info, uintptr_t address) {
  for (size_t i = 0; i < info->dlpi_phnum; i++) {
    const ElfW(Phdr) *p = &info->dlpi_phdr[i];
    if (p->p_type == PT_LOAD &&
        address - (info->dlpi_addr + p->p_vaddr) < p->p_memsz)
      return 1;
  }
  return 0;
}

static int look(struct dl_phdr_info *info, size_t size, void *arg) {
  struct program *program = arg;
  (void)size;
  program->objects++;
  program->base = info->dlpi_addr;
  check(is_loaded(info, (uintptr_t)&look), "this code is in a segment");
  check(is_loaded(info, (uintptr_t)&failed), "this data is in a segment");
  check(is_loaded(info, (uintptr_t)info->dlpi_phdr),
        "the program headers are in a segment");
  for (size_t i = 0; i < info->dlpi_phnum; i++) {
    const ElfW(Phdr) *p = &info->dlpi_phdr[i];
    if (p->p_type != PT_GNU_EH_FRAME)
      continue;
    const uintptr_t at = info->dlpi_addr + p->p_vaddr;
    if (is_loaded(info, at) && is_loaded(info, at + p->p_memsz - 1)) {
      program->header = (const unsigned char *)at;
      program->header_size = p->p_memsz;
    }
  }
  return 0;
}

static int32_t read32(const unsigned char *at) {
  int32_t value;
  memcpy(&value, at, sizeof(value));
  return value;
}

int main(void) {
  struct program program = {0};
  dl_iterate_phdr(look, &program);
  printf("      loaded %#llx above where it was linked\n",
         (unsigned long long)program.base);
  check(program.objects == 1, "one object");
  const unsigned char *h = program.header;
  check(h != NULL, "PT_GNU_EH_FRAME is in a segment");
  if (h == NULL)
    return failed;
  check(h[0] == 1, "its version is 1");
  /* What linkers write: offsets of 4 bytes, the table's from the header, and
   * sorted. */
  const int known = h[1] == 0x1b && h[2] == 0x03 && h[3] == 0x3b;
  check(known, "its numbers are in the usual form");
  if (h[0] != 1 || !known)
    return failed;
  const size_t count = (uint32_t)read32(h + 8);
  check(count > 0 && 12 + 8 * count <= program.header_size,
        "the table is as long as it says");

  size_t low = 0, high = count;
  const intptr_t wanted = (intptr_t)&main - (intptr_t)h;
  while (high - low > 1) {
    const size_t middle = (low + high) / 2;
    if (read32(h + 12 + 8 * middle) <= wanted)
      low = middle;
    else
      high = middle;
  }
  /* The entry: length, distance to its CIE, start of the code from there,
   * length of the code. */
  const unsigned char *entry = h + read32(h + 12 + 8 * low + 4);
  const uintptr_t code = (uintptr_t)entry + 8 + read32(entry + 8);
  check((uintptr_t)&main - code < (uint32_t)read32(entry + 12),
        "the entry found for main covers main");
  const unsigned char *cie = entry + 4 - read32(entry + 4);
  check(cie >= h + 4 + read32(h + 4) && read32(cie + 4) == 0 && cie[8] == 1,
        "its CIE is one");
  printf("unwind: %d FAIL\n", failed);
  return failed;
}
