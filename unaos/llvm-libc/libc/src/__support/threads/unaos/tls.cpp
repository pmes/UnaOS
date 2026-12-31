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
#include "src/__support/macros/properties/architectures.h"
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
  size_t size = 0;
  // The distance between the start of the image and the thread pointer.
  size_t offset = 0;
  // Of the thread pointer.
  size_t align = alignof(uintptr_t);
};

#ifdef LIBC_TARGET_ARCH_IS_X86_64
// The x86_64 TLS ABI (variant II): the image ends at the thread pointer, and
// the word at the thread pointer holds its own address.
constexpr size_t TCB_SIZE = 64;
#elif defined(LIBC_TARGET_ARCH_IS_AARCH64)
// The aarch64 TLS ABI (variant I): the image is after the thread pointer and
// the two words there. The first of them is the loader's: zero without one.
constexpr size_t TCB_SIZE = 2 * sizeof(uintptr_t);
#else
#error "TLS is not implemented for this architecture"
#endif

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
  image.size = tls->p_memsz;
  if (tls->p_align > image.align)
    image.align = tls->p_align;
  // The linker's formulas have the alignment of the program header.
  const size_t skew_mask = tls->p_align > 1 ? tls->p_align - 1 : 0;
#ifdef LIBC_TARGET_ARCH_IS_X86_64
  // The least offset which is not less than the size of the image and equal to
  // -p_vaddr modulo the alignment.
  image.offset = tls->p_memsz + (-(tls->p_vaddr + tls->p_memsz) & skew_mask);
#else
  // The least offset which is not less than TCB_SIZE and equal to p_vaddr
  // modulo the alignment.
  image.offset = TCB_SIZE + ((tls->p_vaddr - TCB_SIZE) & skew_mask);
#endif
  return image;
}

} // anonymous namespace

size_t tls_area_size() {
  TLSImage image = get_tls_image();
#ifdef LIBC_TARGET_ARCH_IS_X86_64
  return image.offset + image.align + TCB_SIZE;
#else
  return TCB_SIZE + image.align + image.offset + image.size;
#endif
}

uintptr_t init_tls_area(void *area) {
  TLSImage image = get_tls_image();
#ifdef LIBC_TARGET_ARCH_IS_X86_64
  uintptr_t tp = reinterpret_cast<uintptr_t>(area) + image.offset;
  tp = (tp + image.align - 1) & -image.align;
  *reinterpret_cast<uintptr_t *>(tp) = tp;
  uintptr_t data = tp - image.offset;
#else
  uintptr_t tp = reinterpret_cast<uintptr_t>(area);
  tp = (tp + image.align - 1) & -image.align;
  uintptr_t data = tp + image.offset;
#endif
  if (image.init_size > 0)
    inline_memcpy(reinterpret_cast<char *>(data), image.start, image.init_size);
  return tp;
}

} // namespace internal
} // namespace LIBC_NAMESPACE_DECL
