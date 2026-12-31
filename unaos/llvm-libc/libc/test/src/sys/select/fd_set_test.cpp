//===-- Unittests for the macros of sys/select.h --------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "include/llvm-libc-macros/sys-select-macros.h"
#include "include/llvm-libc-types/fd_set.h"
#include "test/UnitTest/Test.h"

TEST(LlvmLibcFdSetTest, ClearOne) {
  fd_set set;
  FD_ZERO(&set);
  for (int fd = 0; fd < 130; ++fd)
    FD_SET(fd, &set);
  FD_CLR(1, &set);
  FD_CLR(127, &set);
  for (int fd = 0; fd < 130; ++fd)
    ASSERT_EQ(FD_ISSET(fd, &set), fd == 1 || fd == 127 ? 0 : 1);
  ASSERT_EQ(FD_ISSET(130, &set), 0);
}

TEST(LlvmLibcFdSetTest, ZeroOneOfSeveral) {
  fd_set sets[2];
  FD_ZERO(&sets[0]);
  FD_ZERO(&sets[1]);
  FD_SET(3, &sets[0]);
  FD_SET(3, &sets[1]);
  for (int i = 1; i < 2; ++i)
    FD_ZERO(&sets[i]);
  ASSERT_EQ(FD_ISSET(3, &sets[0]), 1);
  ASSERT_EQ(FD_ISSET(3, &sets[1]), 0);
}
