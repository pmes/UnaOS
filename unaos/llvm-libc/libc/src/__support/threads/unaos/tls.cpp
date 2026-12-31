//===-- Thread local storage of a UnaOS program ---------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/__support/threads/unaos/tls.h"
#include "hdr/elf_proxy.h"
#include "hdr/link_macros.h"
#include "hdr/stdint_proxy.h"
#include "hdr/types/size_t.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"
#include "src/string/memory_utils/inline_memcpy.h"

// The program's own file header. The linker defines the symbol, and the kernel
// loads the header and the program headers with the first segment.
extern "C" [[gnu::visibility("hidden")]] const ElfW(Ehdr) __ehdr_start;

namespace LIBC_NAMESPACE_DECL {
namespace internal {

namespace {

// What the program file says about its TLS.
struct TLSImage {
  const char *start = nullptr;
  // The size of .tdata. The rest of the image is zero.
  size_t init_size = 0;
  // The distance from the start of the image to the thread pointer.
  size_t offset = 0;
  size_t align = alignof(uintptr_t);
};

// The x86_64 TLS ABI (variant II): the image ends at the thread pointer, and
// the word at the thread pointer holds its own address.
constexpr size_t TCB_SIZE = 64;

TLSImage get_tls_image() {
  uintptr_t header = reinterpret_cast<uintptr_t>(&__ehdr_start);
  const auto *phdrs =
      reinterpret_cast<const ElfW(Phdr) *>(header + __ehdr_start.e_phoff);

  TLSImage image;
  const ElfW(Phdr) *tls = nullptr;
  // The difference between the program's addresses in memory and in the file.
  uintptr_t base = header;
  for (size_t i = 0; i < __ehdr_start.e_phnum; ++i) {
    if (phdrs[i].p_type == PT_LOAD && phdrs[i].p_offset == 0)
      base = header - phdrs[i].p_vaddr;
    if (phdrs[i].p_type == PT_TLS)
      tls = &phdrs[i];
  }
  if (tls == nullptr)
    return image;

  image.start = reinterpret_cast<const char *>(base + tls->p_vaddr);
  image.init_size = tls->p_filesz;
  if (tls->p_align > image.align)
    image.align = tls->p_align;
  // The least offset which is not less than the size of the image and equal to
  // -p_vaddr modulo the alignment.
  image.offset =
      tls->p_memsz + (-(tls->p_vaddr + tls->p_memsz) & (image.align - 1));
  return image;
}

} // anonymous namespace

size_t tls_area_size() {
  TLSImage image = get_tls_image();
  return image.offset + image.align + TCB_SIZE;
}

uintptr_t init_tls_area(void *area) {
  TLSImage image = get_tls_image();
  uintptr_t tp = reinterpret_cast<uintptr_t>(area) + image.offset;
  tp = (tp + image.align - 1) & -image.align;
  *reinterpret_cast<uintptr_t *>(tp) = tp;
  if (image.init_size > 0)
    inline_memcpy(reinterpret_cast<char *>(tp - image.offset), image.start,
                  image.init_size);
  return tp;
}

} // namespace internal
} // namespace LIBC_NAMESPACE_DECL
