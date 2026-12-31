//===-- UnaOS implementation of getsockopt --------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/socket/getsockopt.h"
#include "hdr/errno_macros.h"
#include "hdr/sys_socket_macros.h"
#include "hdr/types/struct_in_addr.h"
#include "hdr/types/struct_linger.h"
#include "hdr/types/struct_timeval.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/common.h"
#include "src/__support/endian_internal.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include "src/__support/time/units.h"
#include "src/string/memory_utils/inline_memcpy.h"
#include "src/sys/socket/unaos/options.h"

#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, getsockopt,
                   (int sockfd, int level, int optname, void *__restrict optval,
                    socklen_t *__restrict optlen)) {
  using namespace time_units;
  using internal::OptionForm;
  const auto *option = internal::find_option(level, optname);
  if (option == nullptr || option->form == OptionForm::IPV4_GROUP ||
      option->form == OptionForm::IPV6_GROUP) {
    libc_errno = ENOPROTOOPT;
    return -1;
  }
  auto result = unaos_syscalls::syscall_checked<long>(SYS_NET_OPTION, sockfd,
                                                      option->option, 0, 0);
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  const long value = result.value();

  union {
    int number;
    struct linger linger;
    struct timeval time;
    struct in_addr address;
  } answer = {};
  socklen_t size = sizeof(answer.number);
  switch (option->form) {
  case OptionForm::KIND:
    answer.number = value == UNAOS_NET_STREAM ? SOCK_STREAM : SOCK_DGRAM;
    break;
  case OptionForm::DOMAIN:
    answer.number = value == UNAOS_NET_V4 ? AF_INET : AF_INET6;
    break;
  case OptionForm::PROTOCOL:
    answer.number = value == UNAOS_NET_STREAM ? IPPROTO_TCP : IPPROTO_UDP;
    break;
  case OptionForm::LINGER:
    answer.linger.l_onoff = value != UNAOS_NET_LINGER_OFF;
    if (answer.linger.l_onoff)
      answer.linger.l_linger = static_cast<int>(value / 1000);
    size = sizeof(answer.linger);
    break;
  case OptionForm::TIME:
    answer.time.tv_sec = value / 1_s_ns;
    answer.time.tv_usec =
        static_cast<decltype(answer.time.tv_usec)>(value % 1_s_ns / 1_us_ns);
    size = sizeof(answer.time);
    break;
  case OptionForm::IPV4_ADDRESS:
    answer.address.s_addr =
        Endian::to_big_endian(static_cast<in_addr_t>(value));
    size = sizeof(answer.address);
    break;
  default:
    answer.number = static_cast<int>(value);
  }
  if (*optlen > size)
    *optlen = size;
  inline_memcpy(optval, &answer, *optlen);
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
