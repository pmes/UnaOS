//===-- Unittests for inet_pton -------------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "hdr/errno_macros.h"
#include "hdr/sys_socket_macros.h"
#include "src/arpa/inet/inet_pton.h"
#include "test/UnitTest/ErrnoCheckingTest.h"
#include "test/UnitTest/Test.h"

using LlvmLibcInetPtonTest = LIBC_NAMESPACE::testing::ErrnoCheckingTest;
using LIBC_NAMESPACE::inet_pton;

TEST_F(LlvmLibcInetPtonTest, InvalidFamily) {
  unsigned char buf[16];
  ASSERT_EQ(-1, inet_pton(AF_INET + AF_INET6 + 1, "127.0.0.1", buf));
  ASSERT_ERRNO_EQ(EAFNOSUPPORT);
}

TEST_F(LlvmLibcInetPtonTest, IPv4) {
  unsigned char buf[4];
  ASSERT_EQ(1, inet_pton(AF_INET, "127.0.20.255", buf));
  EXPECT_EQ(buf[0], static_cast<unsigned char>(127));
  EXPECT_EQ(buf[1], static_cast<unsigned char>(0));
  EXPECT_EQ(buf[2], static_cast<unsigned char>(20));
  EXPECT_EQ(buf[3], static_cast<unsigned char>(255));
  for (const char *wrong :
       {"", "1", "1.2.3", "1.2.3.", "1.2.3.4.", "1.2.3.4 ", " 1.2.3.4",
        "1.2.3.256", "1.2.3.04", "1..3.4", "0x1.2.3.4", "1.2.3.-4", "::1"})
    EXPECT_EQ(0, inet_pton(AF_INET, wrong, buf));
}

TEST_F(LlvmLibcInetPtonTest, IPv6) {
  struct {
    const char *text;
    unsigned char bytes[16];
  } const RIGHT[] = {
      {"::", {}},
      {"::1", {0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1}},
      {"1::", {0, 1}},
      {"fe80::aBc:1",
       {0xfe, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xa, 0xbc, 0, 1}},
      {"1:2:3:4:5:6:7:8", {0, 1, 0, 2, 0, 3, 0, 4, 0, 5, 0, 6, 0, 7, 0, 8}},
      {"1:2:3:4:5:6:7::", {0, 1, 0, 2, 0, 3, 0, 4, 0, 5, 0, 6, 0, 7}},
      {"::2:3:4:5:6:7:8", {0, 0, 0, 2, 0, 3, 0, 4, 0, 5, 0, 6, 0, 7, 0, 8}},
      {"::ffff:1.2.3.4",
       {0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 1, 2, 3, 4}},
      {"1:2:3:4:5:6:1.2.3.4", {0, 1, 0, 2, 0, 3, 0, 4, 0, 5, 0, 6, 1, 2, 3, 4}},
  };
  unsigned char buf[16];
  for (const auto &right : RIGHT) {
    ASSERT_EQ(1, inet_pton(AF_INET6, right.text, buf));
    for (int i = 0; i < 16; ++i)
      EXPECT_EQ(buf[i], right.bytes[i]);
  }
  for (const char *wrong : {"",
                            ":",
                            ":1",
                            "1:",
                            "1",
                            ":::",
                            "1:::2",
                            "1::2::3",
                            "1::2:",
                            "1:2:3:4:5:6:7",
                            "1:2:3:4:5:6:7:",
                            "1:2:3:4:5:6:7:8:9",
                            "1:2:3:4::5:6:7:8",
                            "12345::",
                            "::g",
                            "::1%1",
                            "::1.2.3",
                            "::1.2.3.4:5",
                            "1.2.3.4",
                            "1:2:3:4:5:6:7:1.2.3.4",
                            "::1 "})
    EXPECT_EQ(0, inet_pton(AF_INET6, wrong, buf));
}
