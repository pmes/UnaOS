//===-- Common parts of sinh, cosh and tanh ---------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_MATH_SINHCOSHTANH_UTILS_H
#define LLVM_LIBC_SRC___SUPPORT_MATH_SINHCOSHTANH_UTILS_H

#include "exp_constants.h" // Lookup tables EXP2_MID1 and EXP2_MID2.
#include "exp_dfloat256.h"
#include "src/__support/CPP/bit.h"
#include "src/__support/FPUtil/FEnvImpl.h"
#include "src/__support/FPUtil/FPBits.h"
#include "src/__support/FPUtil/PolyEval.h"
#include "src/__support/FPUtil/double_double.h"
#include "src/__support/FPUtil/dyadic_float.h"
#include "src/__support/FPUtil/multiply_add.h"
#include "src/__support/FPUtil/rounding_mode.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"
#include "src/__support/macros/optimization.h"

namespace LIBC_NAMESPACE_DECL {

namespace math {

namespace hyperbolic_internal {

using dfloat256_internal::DFloat256;
using fputil::DoubleDouble;

// 2^hi * v, if that is a normal number, or v is rounded up to 2^(1024 - hi).
LIBC_INLINE double scale(int hi, double v) {
  return cpp::bit_cast<double>(cpp::bit_cast<uint64_t>(v) +
                               (static_cast<uint64_t>(hi) << 52));
}

// e^x = 2^hi * (m.hi + m.lo) for 0 <= x < 2^10, with 1 <= m < 2 and a relative
// error of less than 2^-97.
//   x = (hi + mid1 + mid2) * log(2) + dx, where mid1 * 2^6 and mid2 * 2^12 are
//   integers and |dx| < 2^-13 + 2^-30.
// See expm1.h for how these are found.
struct ScaledExp {
  int hi;
  DoubleDouble m;
};

LIBC_INLINE ScaledExp exp_dd(double x) {
  // -2^-12 * log(2) in 4 parts, the first two of 30 bits. Errors < 1.5 * 2^-133
  constexpr double M_HI = -0x1.62e42ffp-13;
  constexpr double M_MID = 0x1.718432ap-47;
  constexpr double M_LO = 0x1.b0e2633fe0685p-79;

  const double tmp =
      fputil::multiply_add(x, 0x1.71547652b82fep+0, 0x1.8000'0000'4p21);
  const int k = static_cast<int>(cpp::bit_cast<uint64_t>(tmp) >> 19);
  const double kd = static_cast<double>(k);
  const auto &mid1 = EXP2_MID1[(k >> 6) & 0x3f];
  const auto &mid2 = EXP2_MID2[k & 0x3f];

  const double t1 = fputil::multiply_add(kd, M_HI, x); // exact
  const double t2 = kd * M_MID;                        // exact
  const double t3 = kd * M_LO;                         // Error < 2^-130
  DoubleDouble dx = fputil::exact_add<false>(t1, t2);
  dx.lo += t3;

  // (e^dx - 1) / dx with the Taylor polynomial of degree 6, of which the last 3
  // coefficients need no more than double precision:
  //   error < 2^-13*7 / 8! + 2^-13*4 * 2^-53 / 5! + 2^-103 < 2^-102.
  const double p_hi =
      fputil::polyeval(dx.hi, 0x1.1111111111111p-7, 0x1.6c16c16c16c17p-10,
                       0x1.a01a01a01a01ap-13);
  DoubleDouble p = fputil::polyeval(
      dx, DoubleDouble{0.0, 1.0}, DoubleDouble{0.0, 0.5},
      DoubleDouble{0x1.5555555555555p-57, 0x1.5555555555555p-3},
      DoubleDouble{0x1.5555555555555p-59, 0x1.5555555555555p-5},
      DoubleDouble{0x1.1111111111111p-63, p_hi});

  const DoubleDouble mid = fputil::quick_mult(DoubleDouble{mid1.mid, mid1.hi},
                                              DoubleDouble{mid2.mid, mid2.hi});
  return {k >> 12, fputil::multiply_add(fputil::quick_mult(mid, dx), p, mid)};
}

// e^x * 2^-hi and e^-x * 2^-hi for 2^-3 <= x < 2^10.
struct ExpPair {
  int hi;
  DoubleDouble pos;
  DoubleDouble neg;
};

LIBC_INLINE ExpPair exp_pm_dd(double x) {
  const ScaledExp e = exp_dd(x);
  // e^-x is less than 2^-100 of e^x.
  if (e.hi > 50)
    return {e.hi, e.m, {0.0, 0.0}};
  DoubleDouble inv = fputil::div(DoubleDouble{0.0, 1.0}, e.m);
  const double down =
      fputil::FPBits<double>::create_value(
          Sign::POS,
          static_cast<uint64_t>(fputil::FPBits<double>::EXP_BIAS - 2 * e.hi), 0)
          .get_val();
  inv.hi *= down;
  inv.lo *= down;
  return {e.hi, e.m, inv};
}

// For |x| < 2^-3, with y = x^2:
//   sinh(x) = x + x * y * (1/3! + y * (1/5! + y * (1/7! + ...)))
// Relative error: the first term left out is less than 2^-42 / 15! < 2^-82,
// what is in double precision has an error of 2^-18 * 2^-53 / 7! < 2^-83.
LIBC_INLINE DoubleDouble sinh_small(double x, const DoubleDouble &y) {
  const double q =
      fputil::polyeval(y.hi, 0x1.a01a01a01a01ap-13, 0x1.71de3a556c734p-19,
                       0x1.ae64567f544e4p-26, 0x1.6124613a86d09p-33);
  DoubleDouble p = fputil::add(
      DoubleDouble{0x1.1111111111111p-63, 0x1.1111111111111p-7}, y.hi * q);
  p = fputil::multiply_add(
      y, p, DoubleDouble{0x1.5555555555555p-57, 0x1.5555555555555p-3});
  p = fputil::quick_mult(x, fputil::quick_mult(y, p));
  return fputil::add(DoubleDouble{0.0, x}, p);
}

// For |x| < 2^-3, with y = x^2:
//   cosh(x) = 1 + y * (1/2! + y * (1/4! + y * (1/6! + ...)))
// Error: 2^-42 / 14! < 2^-78 and 2^-18 * 2^-53 / 6! < 2^-80.
LIBC_INLINE DoubleDouble cosh_small(const DoubleDouble &y) {
  const double q =
      fputil::polyeval(y.hi, 0x1.6c16c16c16c17p-10, 0x1.a01a01a01a01ap-16,
                       0x1.27e4fb7789f5cp-22, 0x1.1eed8eff8d898p-29);
  DoubleDouble p = fputil::add(
      DoubleDouble{0x1.5555555555555p-59, 0x1.5555555555555p-5}, y.hi * q);
  p = fputil::multiply_add(y, p, DoubleDouble{0.0, 0.5});
  return fputil::multiply_add(y, p, DoubleDouble{0.0, 1.0});
}

#ifndef LIBC_MATH_HAS_SKIP_ACCURATE_PASS
// pos = e^|x| / 2 and neg = e^-|x| / 2. For |x| > 2^-28 their difference has an
// error of less than 2^-240 / 2^-27 of it, which is more than enough to round
// correctly: no value of sinh, cosh or tanh but the one of 0 is a double or
// between two, and one that is nearer to such a point than 2^-130 is not to be
// expected in the 2^64 inputs.
LIBC_INLINE void exp_pm_f256(double x_abs, DFloat256 &pos, DFloat256 &neg) {
  pos = dfloat256_internal::exp_f256(DFloat256(x_abs));
  neg = fputil::approx_reciprocal(pos);
  pos.exponent -= 1;
  neg.exponent -= 1;
}
#endif // !LIBC_MATH_HAS_SKIP_ACCURATE_PASS

// f(x) for an x so small that f(x) is x and a bit more (is_up), or less.
LIBC_INLINE double nearly_x(double x, bool is_up) {
  using FPBits = fputil::FPBits<double>;
  FPBits xbits(x);
  if (LIBC_UNLIKELY(xbits.is_zero()))
    return x;
  const double tiny = (xbits.is_neg() == is_up) ? -0x1.0p-1022 : 0x1.0p-1022;
  // Up to 2^-900 scale it up before rounding, and then back.
  if (LIBC_UNLIKELY(xbits.abs().get_val() < 0x1.0p-900))
    return 0x1.0p-200 * fputil::multiply_add(x, 0x1.0p+200, tiny);
  return x + tiny;
}

// sinh and cosh above the largest number whose result is finite.
LIBC_INLINE double overflow(Sign sign) {
  using FPBits = fputil::FPBits<double>;
#ifndef LIBC_MATH_HAS_ASSUME_ROUND_NEAREST_ONLY
  // Not const: then it would be evaluated at compile time, and be FE_TONEAREST.
  int rounding = fputil::quick_get_round();
  if (rounding == FE_TOWARDZERO ||
      rounding == (sign.is_neg() ? FE_UPWARD : FE_DOWNWARD))
    return FPBits::max_normal(sign).get_val();
#endif // !LIBC_MATH_HAS_ASSUME_ROUND_NEAREST_ONLY
  fputil::set_errno_if_required(ERANGE);
  fputil::raise_except_if_required(FE_OVERFLOW);
  return FPBits::inf(sign).get_val();
}

} // namespace hyperbolic_internal

} // namespace math

} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_MATH_SINHCOSHTANH_UTILS_H
