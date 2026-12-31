//===-- Unittests for cosh ------------------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "hdr/stdint_proxy.h"
#include "src/__support/FPUtil/FPBits.h"
#include "src/__support/macros/optimization.h"
#include "src/math/cosh.h"
#include "test/UnitTest/FPMatcher.h"
#include "test/UnitTest/Test.h"
#include "utils/MPFRWrapper/MPFRUtils.h"

#ifdef LIBC_MATH_HAS_SKIP_ACCURATE_PASS
#define TOLERANCE 1
#else
#define TOLERANCE 0
#endif // LIBC_MATH_HAS_SKIP_ACCURATE_PASS

using LlvmLibcCoshTest = LIBC_NAMESPACE::testing::FPTest<double>;

namespace mpfr = LIBC_NAMESPACE::testing::mpfr;

TEST_F(LlvmLibcCoshTest, SomeInputs) {
  constexpr double INPUTS[] = {
      0x1.0p-1074,
      0x1.fffffffffffffp-1023,
      0x1.0p-1022,
      0x1.8p-701,
      0x1.0p-28,
      0x1.0000000000001p-28,
      0x1.fffffffffffffp-4,
      0x1.0p-3,
      0x1.8p-4,
      0x1.921fb54442d18p+0,
      0x1.0p+0,
      0x1.8p+2,
      0x1.3100000000000p+4,
      0x1.4p+5,
      0x1.62e42fefa39efp+9,
      0x1.633ce8fb9f87dp+9,
      0x1.633ce8fb9f87ep+9,
  };
  for (double x : INPUTS) {
    EXPECT_MPFR_MATCH_ALL_ROUNDING(mpfr::Operation::Cosh, x,
                                   LIBC_NAMESPACE::cosh(x), TOLERANCE + 0.5);
    EXPECT_MPFR_MATCH_ALL_ROUNDING(mpfr::Operation::Cosh, -x,
                                   LIBC_NAMESPACE::cosh(-x), TOLERANCE + 0.5);
  }
}

TEST_F(LlvmLibcCoshTest, InDoubleRange) {
  constexpr int COUNT = 12'345;
  constexpr uint64_t START = FPBits(0x1.0p-30).uintval();
  constexpr uint64_t STOP = FPBits(0x1.633ce8fb9f87dp+9).uintval();
  constexpr uint64_t STEP = (STOP - START) / COUNT;
  for (uint64_t v = START; v <= STOP; v += STEP) {
    const double x = FPBits(v).get_val();
    ASSERT_MPFR_MATCH_ALL_ROUNDING(mpfr::Operation::Cosh, x,
                                   LIBC_NAMESPACE::cosh(x), TOLERANCE + 0.5);
    ASSERT_MPFR_MATCH_ALL_ROUNDING(mpfr::Operation::Cosh, -x,
                                   LIBC_NAMESPACE::cosh(-x), TOLERANCE + 0.5);
  }
}
