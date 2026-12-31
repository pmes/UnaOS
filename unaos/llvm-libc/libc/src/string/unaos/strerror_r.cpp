//===-- Implementation of strerror_r --------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/string/unaos/strerror_r.h"
#include "hdr/errno_macros.h"
#include "src/__support/CPP/string_view.h"
#include "src/__support/StringUtil/error_to_string.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"
#include "src/string/memory_utils/inline_memcpy.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, strerror_r, (int err_num, char *buf, size_t buflen)) {
  char unknown[32]; // "Unknown error" and a number.
  const cpp::string_view text =
      get_error_string(err_num, {unknown, sizeof(unknown)});
  // The text of an unknown error may end with its null character already.
  size_t length = text.size();
  while (length > 0 && text[length - 1] == '\0')
    --length;
  if (buflen == 0)
    return ERANGE;
  const size_t copied = length < buflen ? length : buflen - 1;
  inline_memcpy(buf, text.data(), copied);
  buf[copied] = '\0';
  if (copied < length)
    return ERANGE;
  return text.data() == unknown ? EINVAL : 0;
}

} // namespace LIBC_NAMESPACE_DECL
