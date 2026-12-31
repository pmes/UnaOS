//===-- Implementation of __gnu_strerror_r --------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/string/unaos/__gnu_strerror_r.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"
#include "src/string/unaos/strerror_r.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(char *, __gnu_strerror_r,
                   (int err_num, char *buf, size_t buflen)) {
  if (buflen == 0)
    return const_cast<char *>("");
  // The rest does not fit; there is no way to say so.
  LIBC_NAMESPACE::strerror_r(err_num, buf, buflen);
  return buf;
}

} // namespace LIBC_NAMESPACE_DECL
