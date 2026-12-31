//===-- The name of the machine ---------------------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_GET_HOST_NAME_H
#define LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_GET_HOST_NAME_H

#include "hdr/types/size_t.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"
#include "src/string/memory_utils/inline_memcpy.h"
#include <sys/syscall.h> // For syscall numbers

namespace LIBC_NAMESPACE_DECL {
namespace unaos_syscalls {

// With a null character after it, and "localhost" from a kernel without a name.
struct HostName {
  char text[UNAOS_HOST_NAME_MAX + 1];
  size_t length;

  LIBC_INLINE HostName() {
    long result =
        syscall_impl<long>(SYS_HOST_NAME, text, size_t(UNAOS_HOST_NAME_MAX));
    if (result > 0 && result <= UNAOS_HOST_NAME_MAX) {
      length = static_cast<size_t>(result);
    } else {
      constexpr char NAME[] = "localhost";
      length = sizeof(NAME) - 1;
      inline_memcpy(text, NAME, length);
    }
    text[length] = '\0';
  }
};

} // namespace unaos_syscalls
} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_GET_HOST_NAME_H
