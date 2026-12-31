//===-- UnaOS implementation of select ------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/select/select.h"
#include "hdr/errno_macros.h"
#include "hdr/types/size_t.h"
#include "hdr/types/struct_timeval.h"
#include "src/__support/CPP/new.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/alloc-checker.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include "src/__support/time/units.h"

#include <sys/select.h>
#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, select,
                   (int nfds, fd_set *__restrict readfds,
                    fd_set *__restrict writefds, fd_set *__restrict exceptfds,
                    struct timeval *__restrict timeout)) {
  using namespace time_units;
  if (nfds < 0 || nfds > FD_SETSIZE ||
      (timeout != nullptr && (timeout->tv_sec < 0 || timeout->tv_usec < 0))) {
    libc_errno = EINVAL;
    return -1;
  }

  // The kernel wants an array with an entry for each that is waited for.
  constexpr int ON_STACK = 16;
  unaos_poll_item stack_items[ON_STACK];
  unaos_poll_item *items = stack_items;
  AllocChecker ac;
  if (nfds > ON_STACK) {
    items = new (ac) unaos_poll_item[static_cast<size_t>(nfds)];
    if (!ac) {
      libc_errno = ENOMEM;
      return -1;
    }
  }
  size_t count = 0;
  for (int fd = 0; fd < nfds; ++fd) {
    unsigned want = 0;
    if (readfds != nullptr && FD_ISSET(fd, readfds))
      want |= UNAOS_POLL_READ;
    if (writefds != nullptr && FD_ISSET(fd, writefds))
      want |= UNAOS_POLL_WRITE;
    // There is no urgent data, so nothing is ever exceptional.
    if (want != 0)
      items[count++] = {static_cast<unsigned long long>(fd), want, 0};
  }

  unsigned long long wait = UNAOS_NO_TIMEOUT;
  long nanoseconds;
  if (timeout != nullptr &&
      !__builtin_mul_overflow(timeout->tv_sec, 1_s_ns, &nanoseconds) &&
      !__builtin_add_overflow(nanoseconds, timeout->tv_usec * 1_us_ns,
                              &nanoseconds))
    wait = static_cast<unsigned long long>(nanoseconds);
  auto result =
      unaos_syscalls::syscall_checked<int>(SYS_POLL, items, count, wait);

  int ready = 0;
  if (result) {
    if (readfds != nullptr)
      FD_ZERO(readfds);
    if (writefds != nullptr)
      FD_ZERO(writefds);
    if (exceptfds != nullptr)
      FD_ZERO(exceptfds);
    for (size_t i = 0; i < count; ++i) {
      // At the end of a stream neither reading nor writing would wait.
      const unsigned answer = (items[i].ready & UNAOS_POLL_END)
                                  ? items[i].want
                                  : items[i].ready & items[i].want;
      const int fd = static_cast<int>(items[i].handle);
      if (answer & UNAOS_POLL_READ) {
        FD_SET(fd, readfds);
        ++ready;
      }
      if (answer & UNAOS_POLL_WRITE) {
        FD_SET(fd, writefds);
        ++ready;
      }
    }
  }
  if (items != stack_items)
    delete[] items;
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  return ready;
}

} // namespace LIBC_NAMESPACE_DECL
