//===-- Several buffers as one ----------------------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_JOINED_BUFFER_H
#define LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_JOINED_BUFFER_H

#include "hdr/errno_macros.h"
#include "hdr/types/size_t.h"
#include "hdr/types/struct_iovec.h"
#include "src/__support/CPP/new.h"
#include "src/__support/alloc-checker.h"
#include "src/__support/common.h"
#include "src/__support/error_or.h"
#include "src/__support/macros/config.h"
#include "src/string/memory_utils/inline_memcpy.h"

namespace LIBC_NAMESPACE_DECL {
namespace internal {

// The kernel reads and writes one buffer at a time. A datagram must be sent and
// received whole, so what is not longer than the longest one goes through
// memory of its own. Of more, the first buffer that is not empty is enough: on
// anything but a datagram socket a call may do less than it was asked to.
class JoinedBuffer {
  static constexpr size_t ON_STACK = 1024;
  static constexpr size_t LONGEST = 65536;
  char on_stack[ON_STACK];
  char *memory = nullptr;
  const struct iovec *parts = nullptr;
  size_t count = 0;

public:
  void *data = nullptr;
  size_t size = 0;

  LIBC_INLINE JoinedBuffer() = default;
  JoinedBuffer(const JoinedBuffer &) = delete;
  JoinedBuffer &operator=(const JoinedBuffer &) = delete;
  LIBC_INLINE ~JoinedBuffer() { delete[] memory; }

  // 0 or an error.
  LIBC_INLINE int join(const struct iovec *buffers, size_t number) {
    size_t total = 0, filled = 0;
    const struct iovec *first = nullptr;
    for (size_t i = 0; i < number; ++i) {
      if (buffers[i].iov_len == 0)
        continue;
      if (first == nullptr)
        first = &buffers[i];
      ++filled;
      if (__builtin_add_overflow(total, buffers[i].iov_len, &total))
        return EINVAL;
    }
    if (total > static_cast<size_t>(__PTRDIFF_MAX__))
      return EINVAL;
    if (filled == 0)
      return 0;
    if (filled == 1 || total > LONGEST) {
      data = first->iov_base;
      size = first->iov_len;
      return 0;
    }
    data = on_stack;
    if (total > ON_STACK) {
      AllocChecker ac;
      memory = new (ac) char[total];
      if (!ac)
        return ENOMEM;
      data = memory;
    }
    parts = buffers;
    count = number;
    size = total;
    return 0;
  }

  // Before writing.
  LIBC_INLINE void gather() {
    char *to = static_cast<char *>(data);
    for (size_t i = 0; i < count; ++i) {
      inline_memcpy(to, parts[i].iov_base, parts[i].iov_len);
      to += parts[i].iov_len;
    }
  }

  // After reading |length| bytes.
  LIBC_INLINE void scatter(size_t length) {
    const char *from = static_cast<const char *>(data);
    for (size_t i = 0; i < count && length > 0; ++i) {
      const size_t part = parts[i].iov_len < length ? parts[i].iov_len : length;
      inline_memcpy(parts[i].iov_base, from, part);
      from += part;
      length -= part;
    }
  }
};

} // namespace internal
} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_JOINED_BUFFER_H
