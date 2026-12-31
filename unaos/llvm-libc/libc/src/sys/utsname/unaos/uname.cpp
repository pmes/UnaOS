//===-- UnaOS implementation of uname -------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/utsname/uname.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"
#include "src/string/memory_utils/inline_memcpy.h"

#include <sys/utsname.h>

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, uname, (struct utsname * name)) {
  // The kernel has no name for the machine and does not tell its version.
  *name = {};
  constexpr char UNAOS[] = "unaos";
  inline_memcpy(name->sysname, UNAOS, sizeof(UNAOS));
  inline_memcpy(name->nodename, UNAOS, sizeof(UNAOS));
#ifdef LIBC_TARGET_ARCH_IS_X86_64
  constexpr char MACHINE[] = "x86_64";
#elif defined(LIBC_TARGET_ARCH_IS_AARCH64)
  constexpr char MACHINE[] = "aarch64";
#endif
  inline_memcpy(name->machine, MACHINE, sizeof(MACHINE));
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
