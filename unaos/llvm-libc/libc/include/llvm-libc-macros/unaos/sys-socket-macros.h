//===-- Definition of macros from sys/socket.h ------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_MACROS_UNAOS_SYS_SOCKET_MACROS_H
#define LLVM_LIBC_MACROS_UNAOS_SYS_SOCKET_MACROS_H

// The numbers are Linux's. Only what the kernel can do is here, so that a
// program which asks with #ifdef is told the truth: no Unix domain, raw or
// packet sockets, no urgent data, no control messages.

#define AF_UNSPEC 0
#define AF_INET 2
#define AF_INET6 10

#define PF_UNSPEC AF_UNSPEC
#define PF_INET AF_INET
#define PF_INET6 AF_INET6

#define SOCK_STREAM 1
#define SOCK_DGRAM 2

// No program gets a handle which it is not given, so this is always so.
#define SOCK_CLOEXEC 0x80000
#define SOCK_NONBLOCK 0x800

#define SOMAXCONN 4096

#define SOL_SOCKET 1

#define SO_REUSEADDR 2
#define SO_TYPE 3
#define SO_ERROR 4
#define SO_BROADCAST 6
#define SO_SNDBUF 7
#define SO_RCVBUF 8
#define SO_KEEPALIVE 9
#define SO_LINGER 13
#define SO_RCVTIMEO 20
#define SO_SNDTIMEO 21
#define SO_ACCEPTCONN 30
#define SO_PROTOCOL 38
#define SO_DOMAIN 39

#define SHUT_RD 0
#define SHUT_WR 1
#define SHUT_RDWR 2

#define MSG_PEEK 0x02
#define MSG_TRUNC 0x20
#define MSG_DONTWAIT 0x40
#define MSG_WAITALL 0x100
#define MSG_NOSIGNAL 0x4000 // There are no signals, so this is always so.

#endif // LLVM_LIBC_MACROS_UNAOS_SYS_SOCKET_MACROS_H
