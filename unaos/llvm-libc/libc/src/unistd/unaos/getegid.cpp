//===-- UnaOS implementation of getegid -----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/unistd/getegid.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/whoami.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(gid_t, getegid, ()) {
  unaos_syscalls::WhoAmI user;
  auto result = user.read();
  // Without a login there is no user.
  return result ? result.value()->gid : static_cast<gid_t>(-1);
}

} // namespace LIBC_NAMESPACE_DECL
