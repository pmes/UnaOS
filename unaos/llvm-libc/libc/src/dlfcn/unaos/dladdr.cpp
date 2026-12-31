//===-- UnaOS implementation of dladdr ------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/dlfcn/dladdr.h"
#include "hdr/limits_macros.h"
#include "hdr/stdint_proxy.h"
#include "src/__support/CPP/optional.h"
#include "src/__support/CPP/span.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include "src/__support/threads/callonce.h"
#include <elf.h>
#include <link.h>

#include <sys/syscall.h> // For syscall numbers.

extern "C" [[gnu::visibility("hidden")]] const ElfW(Ehdr) __ehdr_start;

namespace LIBC_NAMESPACE_DECL {

static char path[PATH_MAX];

LLVM_LIBC_FUNCTION(int, dladdr,
                   (const void *__restrict addr, Dl_info *__restrict info)) {
  // The program is the only object, and the names in it are not in memory.
  const uintptr_t header = reinterpret_cast<uintptr_t>(&__ehdr_start);
  const uintptr_t address = reinterpret_cast<uintptr_t>(addr);
  const cpp::span<const ElfW(Phdr)> segments(
      reinterpret_cast<const ElfW(Phdr) *>(header + __ehdr_start.e_phoff),
      __ehdr_start.e_phnum);
  bool found = false;
  // Where the program is minus where it was linked. The first segment that is
  // loaded begins with the header.
  cpp::optional<uintptr_t> difference;
  for (const ElfW(Phdr) & segment : segments) {
    if (segment.p_type != PT_LOAD)
      continue;
    if (!difference)
      difference =
          cpp::optional<uintptr_t>(header + segment.p_offset - segment.p_vaddr);
    if (address - (*difference + segment.p_vaddr) < segment.p_memsz)
      found = true;
  }
  if (!found)
    return 0;

  static CallOnceFlag once = callonce_impl::NOT_CALLED;
  callonce(&once, [] {
    long length = syscall_impl<long>(SYS_START_INFO, UNAOS_START_EXE, path,
                                     sizeof(path) - 1);
    path[length > 0 && length < static_cast<long>(sizeof(path)) ? length : 0] =
        '\0';
  });
  // Without a path there is nothing to say.
  if (path[0] == '\0')
    return 0;
  *info = {path, reinterpret_cast<void *>(header), nullptr, nullptr};
  return 1;
}

} // namespace LIBC_NAMESPACE_DECL
