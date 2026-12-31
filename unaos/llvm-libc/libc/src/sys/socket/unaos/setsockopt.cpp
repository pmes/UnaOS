//===-- UnaOS implementation of setsockopt --------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/socket/setsockopt.h"
#include "hdr/errno_macros.h"
#include "hdr/types/struct_in_addr.h"
#include "hdr/types/struct_linger.h"
#include "hdr/types/struct_timeval.h"
#include "src/__support/CPP/limits.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/common.h"
#include "src/__support/endian_internal.h"
#include "src/__support/error_or.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include "src/__support/time/units.h"
#include "src/string/memory_utils/inline_memcpy.h"
#include "src/sys/socket/unaos/options.h"

#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

using internal::OptionForm;

// The kernel finds the interface by its address, not by its number, which is in
// a struct ip_mreqn only.
static bool names_interface_by_number(const void *from, socklen_t length) {
  return length >= sizeof(struct ip_mreqn) &&
         static_cast<const struct ip_mreqn *>(from)->imr_ifindex != 0;
}

static ErrorOr<unaos_net_group> read_group(OptionForm form, const void *from,
                                           socklen_t length) {
  unaos_net_group group = {};
  if (form == OptionForm::IPV4_GROUP) {
    if (length < sizeof(struct ip_mreq))
      return Error(EINVAL);
    if (names_interface_by_number(from, length))
      return Error(EOPNOTSUPP);
    const auto &request = *static_cast<const struct ip_mreq *>(from);
    group.group.family = group.iface.family = UNAOS_NET_V4;
    inline_memcpy(group.group.addr, &request.imr_multiaddr,
                  sizeof(request.imr_multiaddr));
    inline_memcpy(group.iface.addr, &request.imr_interface,
                  sizeof(request.imr_interface));
    return group;
  }
  if (length < sizeof(struct ipv6_mreq))
    return Error(EINVAL);
  const auto &request = *static_cast<const struct ipv6_mreq *>(from);
  group.group.family = group.iface.family = UNAOS_NET_V6;
  inline_memcpy(group.group.addr, &request.ipv6mr_multiaddr,
                sizeof(request.ipv6mr_multiaddr));
  group.iface.scope = request.ipv6mr_interface;
  return group;
}

static ErrorOr<long> read_value(OptionForm form, const void *from,
                                socklen_t length) {
  using namespace time_units;
  switch (form) {
  case OptionForm::LINGER: {
    struct linger linger;
    if (length < sizeof(linger))
      return Error(EINVAL);
    inline_memcpy(&linger, from, sizeof(linger));
    if (linger.l_onoff == 0)
      return UNAOS_NET_LINGER_OFF;
    if (linger.l_linger < 0)
      return Error(EINVAL);
    const long milliseconds = linger.l_linger * 1000L;
    return milliseconds < UNAOS_NET_LINGER_OFF ? milliseconds
                                               : UNAOS_NET_LINGER_OFF - 1;
  }
  case OptionForm::TIME: {
    struct timeval time;
    if (length < sizeof(time))
      return Error(EINVAL);
    inline_memcpy(&time, from, sizeof(time));
    if (time.tv_sec < 0 || time.tv_usec < 0 || time.tv_usec >= 1_s_us)
      return Error(EDOM);
    long nanoseconds;
    if (__builtin_mul_overflow(time.tv_sec, 1_s_ns, &nanoseconds) ||
        __builtin_add_overflow(nanoseconds, time.tv_usec * 1_us_ns,
                               &nanoseconds))
      return cpp::numeric_limits<long>::max();
    return nanoseconds;
  }
  case OptionForm::IPV4_ADDRESS: {
    // The address is the second in a struct ip_mreq and a struct ip_mreqn.
    struct in_addr address;
    const size_t at = length >= sizeof(struct ip_mreq) ? sizeof(address) : 0;
    if (length < sizeof(address))
      return Error(EINVAL);
    if (names_interface_by_number(from, length))
      return Error(EOPNOTSUPP);
    inline_memcpy(&address, static_cast<const char *>(from) + at,
                  sizeof(address));
    return Endian::to_big_endian(address.s_addr);
  }
  default: {
    int number = 0;
    if (form == OptionForm::BYTE && length == 1)
      number = *static_cast<const unsigned char *>(from);
    else if (length >= sizeof(number))
      inline_memcpy(&number, from, sizeof(number));
    else
      return Error(EINVAL);
    if (number < 0)
      return Error(EINVAL);
    return number;
  }
  }
}

LLVM_LIBC_FUNCTION(int, setsockopt,
                   (int sockfd, int level, int optname, const void *optval,
                    socklen_t optlen)) {
  const auto *option = internal::find_option(level, optname);
  if (option == nullptr || option->read_only) {
    libc_errno = ENOPROTOOPT;
    return -1;
  }
  ErrorOr<int> result = 0;
  if (option->form == internal::OptionForm::IPV4_GROUP ||
      option->form == internal::OptionForm::IPV6_GROUP) {
    auto group = read_group(option->form, optval, optlen);
    if (group)
      result = unaos_syscalls::syscall_checked<int>(
          SYS_NET_GROUP, sockfd, option->option, &group.value(),
          sizeof(unaos_net_group));
    else
      result = Error(group.error());
  } else {
    auto value = read_value(option->form, optval, optlen);
    if (value)
      result = unaos_syscalls::syscall_checked<int>(
          SYS_NET_OPTION, sockfd, option->option, 1, value.value());
    else
      result = Error(value.error());
  }
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
