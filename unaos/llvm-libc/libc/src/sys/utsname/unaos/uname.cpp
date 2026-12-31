//===-- UnaOS implementation of uname -------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/utsname/uname.h"
#include "src/__support/CPP/algorithm.h" // min
#include "src/__support/OSUtil/unaos/syscall_wrappers/get_host_name.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"
#include "src/string/memory_utils/inline_memcpy.h"

#include <sys/utsname.h>

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, uname, (struct utsname * name)) {
  // The kernel does not tell its version.
  *name = {};
  constexpr char UNAOS[] = "unaos";
  inline_memcpy(name->sysname, UNAOS, sizeof(UNAOS));
  const unaos_syscalls::HostName host_name;
  // As much of it as there is room for, with the null character.
  inline_memcpy(name->nodename, host_name.text,
                cpp::min(host_name.length, sizeof(name->nodename) - 1));
#ifdef LIBC_TARGET_ARCH_IS_X86_64
  constexpr char MACHINE[] = "x86_64";
#elif defined(LIBC_TARGET_ARCH_IS_AARCH64)
  constexpr char MACHINE[] = "aarch64";
#endif
  inline_memcpy(name->machine, MACHINE, sizeof(MACHINE));
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
