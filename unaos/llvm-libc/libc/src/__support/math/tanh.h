//===-- Implementation header for tanh --------------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_MATH_TANH_H
#define LLVM_LIBC_SRC___SUPPORT_MATH_TANH_H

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
LIBC_INLINE double tanh(double x) {
  using namespace hyperbolic_internal;
  using FPBits = fputil::FPBits<double>;
  const FPBits xbits(x);
  const double x_abs = xbits.abs().get_val();

  // |x| >= 40, or NaN. As integers: a comparison with a quiet NaN raises
  // FE_INVALID.
  if (LIBC_UNLIKELY(xbits.abs().uintval() >= FPBits(40.0).uintval())) {
    if (xbits.is_signaling_nan()) {
      fputil::raise_except_if_required(FE_INVALID);
      return FPBits::quiet_nan().get_val();
    }
    if (xbits.is_nan())
      return x;
    const double one = FPBits::one(xbits.sign()).get_val();
    // 1 - tanh(x) < 2 * e^(-2x) < 2^-114.
    return xbits.is_inf() ? one : nearly_x(one, false);
  }

  // tanh(x) = x - x^3 / 3 + ...
  if (LIBC_UNLIKELY(x_abs <= 0x1.0p-28))
    return nearly_x(x, false);

  double err;
  DoubleDouble r;
  if (x_abs < 0x1.0p-3) {
    const DoubleDouble y = fputil::exact_mult(x_abs, x_abs);
    r = fputil::div(sinh_small(x_abs, y), cosh_small(y));
    err = r.hi * 0x1.0p-75;
  } else {
    // (e^x - e^-x) / (e^x + e^-x), with an error of less than 2^-93.
    const ExpPair e = exp_pm_dd(x_abs);
    r = fputil::div(fputil::add(e.pos, DoubleDouble{-e.neg.lo, -e.neg.hi}),
                    fputil::add(e.pos, e.neg));
    err = 0x1.0p-90;
  }
  if (xbits.is_neg()) {
    r.hi = -r.hi;
    r.lo = -r.lo;
  }

#ifdef LIBC_MATH_HAS_SKIP_ACCURATE_PASS
  return r.hi + r.lo;
#else
  const double upper = r.hi + (r.lo + err);
  const double lower = r.hi + (r.lo - err);
  if (LIBC_LIKELY(upper == lower))
    return upper;

  // 256-bit precision. This happens for about 1 of 2^21 inputs below 2^-3, and
  // 1 of 2^35 above.
  DFloat256 pos, neg;
  exp_pm_f256(x_abs, pos, neg);
  DFloat256 t =
      fputil::quick_mul(fputil::quick_sub(pos, neg),
                        fputil::approx_reciprocal(fputil::quick_add(pos, neg)));
  t.sign = xbits.sign();
  return static_cast<double>(t);
#endif // LIBC_MATH_HAS_SKIP_ACCURATE_PASS
}

} // namespace math

} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_MATH_TANH_H
