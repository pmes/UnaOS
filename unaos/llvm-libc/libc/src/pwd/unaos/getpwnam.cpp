//===-- UnaOS implementation of getpwnam ----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/pwd/getpwnam.h"
#include "src/__support/CPP/string_view.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include "src/pwd/unaos/passwd_utils.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(struct passwd *, getpwnam, (const char *name)) {
  static struct passwd entry;
  static char buffer[UNAOS_WHOAMI_MAX];
  struct passwd *result;
  int error = read_passwd(
      [name](uid_t, const char *found) {
        return cpp::string_view(found) == name;
      },
      &entry, buffer, sizeof(buffer), &result);
  if (error != 0)
    libc_errno = error;
  return result;
}

} // namespace LIBC_NAMESPACE_DECL
