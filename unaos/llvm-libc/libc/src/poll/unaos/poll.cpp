//===-- UnaOS implementation of poll --------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/poll/poll.h"
#include "hdr/errno_macros.h"
#include "src/__support/CPP/new.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/alloc-checker.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

#include <poll.h>
#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, poll, (pollfd * fds, nfds_t nfds, int timeout)) {
  // The kernel wants an array of its own form.
  constexpr nfds_t ON_STACK = 16;
  unaos_poll_item stack_items[ON_STACK];
  unaos_poll_item *items = stack_items;
  AllocChecker ac;
  if (nfds > ON_STACK) {
    items = new (ac) unaos_poll_item[nfds];
    if (!ac) {
      libc_errno = ENOMEM;
      return -1;
    }
  }

  // An entry with a negative descriptor is left out.
  nfds_t count = 0;
  for (nfds_t i = 0; i < nfds; ++i) {
    fds[i].revents = 0;
    if (fds[i].fd < 0)
      continue;
    unsigned want = 0;
    if (fds[i].events & (POLLIN | POLLRDNORM))
      want |= UNAOS_POLL_READ;
    if (fds[i].events & (POLLOUT | POLLWRNORM))
      want |= UNAOS_POLL_WRITE;
    items[count++] = {static_cast<unsigned long long>(fds[i].fd), want, 0};
  }

  constexpr unsigned long long NS_PER_MS = 1000000;
  auto result = unaos_syscalls::syscall_checked<int>(
      SYS_POLL, items, count,
      timeout < 0 ? UNAOS_NO_TIMEOUT : timeout * NS_PER_MS);

  int ready = 0;
  if (result) {
    count = 0;
    for (nfds_t i = 0; i < nfds; ++i) {
      if (fds[i].fd < 0)
        continue;
      const unsigned answer = items[count++].ready;
      if (answer & UNAOS_POLL_READ)
        fds[i].revents |= fds[i].events & (POLLIN | POLLRDNORM);
      if (answer & UNAOS_POLL_WRITE)
        fds[i].revents |= fds[i].events & (POLLOUT | POLLWRNORM);
      if (answer & UNAOS_POLL_END)
        fds[i].revents |= POLLHUP;
      if (fds[i].revents != 0)
        ++ready;
    }
  }
  if (items != stack_items)
    delete[] items;

  if (!result && result.error() == EBADF) {
    // The kernel says that one is no handle; POSIX has an answer for each.
    for (nfds_t i = 0; i < nfds; ++i) {
      if (fds[i].fd < 0 ||
          syscall_impl<long>(SYS_FILE_FLAGS, fds[i].fd, 0, 0) != -EBADF)
        continue;
      fds[i].revents = POLLNVAL;
      ++ready;
    }
    if (ready > 0)
      return ready;
  }
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  return ready;
}

} // namespace LIBC_NAMESPACE_DECL
