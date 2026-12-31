//===-- Implementation header for sinh --------------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_MATH_SINH_H
#define LLVM_LIBC_SRC___SUPPORT_MATH_SINH_H

#include "sinhcoshtanh_utils.h"
#include "src/__support/FPUtil/FEnvImpl.h"
#include "src/__support/FPUtil/FPBits.h"
#include "src/__support/FPUtil/double_double.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"
#include "src/__support/macros/optimization.h"

namespace LIBC_NAMESPACE_DECL {

namespace math {

// Correctly rounded in all rounding modes, see hyperbolic_internal.
LIBC_INLINE double sinh(double x) {
  using namespace hyperbolic_internal;
  using FPBits = fputil::FPBits<double>;
  const FPBits xbits(x);
  const double x_abs = xbits.abs().get_val();

  // |x| > the largest number whose result is finite, or NaN. As integers: a
  // comparison with a quiet NaN raises FE_INVALID.
  if (LIBC_UNLIKELY(xbits.abs().uintval() >
                    FPBits(0x1.633ce8fb9f87dp+9).uintval())) {
    if (xbits.is_signaling_nan()) {
      fputil::raise_except_if_required(FE_INVALID);
      return FPBits::quiet_nan().get_val();
    }
    if (xbits.is_inf_or_nan())
      return x;
    return overflow(xbits.sign());
  }

  // sinh(x) = x + x^3 / 6 + ...
  if (LIBC_UNLIKELY(x_abs <= 0x1.0p-28))
    return nearly_x(x, true);

  int hi = 1;
  double err;
  DoubleDouble r;
  if (x_abs < 0x1.0p-3) {
    r = sinh_small(x_abs, fputil::exact_mult(x_abs, x_abs));
    err = r.hi * 0x1.0p-78;
  } else {
    // sinh(x) * 2^(1 - hi) = e^x * 2^-hi - e^-x * 2^-hi. The difference is more
    // than 2^-3 and has an error of less than 2^-94.
    const ExpPair e = exp_pm_dd(x_abs);
    hi = e.hi;
    r = fputil::add(e.pos, DoubleDouble{-e.neg.lo, -e.neg.hi});
    err = 0x1.0p-90;
  }
  if (xbits.is_neg()) {
    r.hi = -r.hi;
    r.lo = -r.lo;
  }

#ifdef LIBC_MATH_HAS_SKIP_ACCURATE_PASS
  return scale(hi - 1, r.hi + r.lo);
#else
  const double upper = r.hi + (r.lo + err);
  const double lower = r.hi + (r.lo - err);
  if (LIBC_LIKELY(upper == lower))
    return scale(hi - 1, upper);

  // 256-bit precision. This happens for about 1 of 2^24 inputs below 2^-3, and
  // 1 of 2^35 above.
  DFloat256 pos, neg;
  exp_pm_f256(x_abs, pos, neg);
  DFloat256 s = fputil::quick_sub(pos, neg);
  s.sign = xbits.sign();
  return static_cast<double>(s);
#endif // LIBC_MATH_HAS_SKIP_ACCURATE_PASS
}

} // namespace math

} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_MATH_SINH_H
