//===-- Implementation header for cosh --------------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_MATH_COSH_H
#define LLVM_LIBC_SRC___SUPPORT_MATH_COSH_H

#include "sinhcoshtanh_utils.h"
#include "src/__support/FPUtil/FEnvImpl.h"
#include "src/__support/FPUtil/FPBits.h"
#include "src/__support/FPUtil/double_double.h"
#include "src/__support/FPUtil/except_value_utils.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"
#include "src/__support/macros/optimization.h"

namespace LIBC_NAMESPACE_DECL {

namespace math {

// Correctly rounded in all rounding modes, see hyperbolic_internal.
LIBC_INLINE double cosh(double x) {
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
    if (xbits.is_nan())
      return x;
    if (xbits.is_inf())
      return x_abs;
    return overflow(Sign::POS);
  }

  // cosh(x) = 1 + x^2 / 2 + ...
  if (LIBC_UNLIKELY(x_abs <= 0x1.0p-28)) {
    if (xbits.is_zero())
      return 1.0;
    return fputil::round_result_slightly_up(1.0);
  }

  int hi = 1;
  double err;
  DoubleDouble r;
  if (x_abs < 0x1.0p-3) {
    r = cosh_small(fputil::exact_mult(x_abs, x_abs));
    err = 0x1.0p-76;
  } else {
    // cosh(x) * 2^(1 - hi) = e^x * 2^-hi + e^-x * 2^-hi, with an error of less
    // than 2^-94.
    const ExpPair e = exp_pm_dd(x_abs);
    hi = e.hi;
    r = fputil::add(e.pos, e.neg);
    err = 0x1.0p-90;
  }

#ifdef LIBC_MATH_HAS_SKIP_ACCURATE_PASS
  return scale(hi - 1, r.hi + r.lo);
#else
  const double upper = r.hi + (r.lo + err);
  const double lower = r.hi + (r.lo - err);
  if (LIBC_LIKELY(upper == lower))
    return scale(hi - 1, upper);

  // 256-bit precision. This happens for about 1 of 2^22 inputs below 2^-3, and
  // 1 of 2^36 above.
  DFloat256 pos, neg;
  exp_pm_f256(x_abs, pos, neg);
  return static_cast<double>(fputil::quick_add(pos, neg));
#endif // LIBC_MATH_HAS_SKIP_ACCURATE_PASS
}

} // namespace math

} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_MATH_COSH_H
