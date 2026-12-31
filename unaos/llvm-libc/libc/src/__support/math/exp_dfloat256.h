//===-- e^x with 256 bits, for the last pass of other functions -*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_MATH_EXP_DFLOAT256_H
#define LLVM_LIBC_SRC___SUPPORT_MATH_EXP_DFLOAT256_H

#include "src/__support/FPUtil/dyadic_float.h"
#include "src/__support/FPUtil/nearest_integer.h"
#include "src/__support/integer_literals.h"
#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {

namespace math {

namespace dfloat256_internal {

using LIBC_NAMESPACE::operator""_u256;
using DFloat256 = fputil::DyadicFloat<256>;

// round(log(2), 256, RN)
LIBC_INLINE_VAR constexpr DFloat256 LOG_2{
    Sign::POS, -256,
    0xb17217f7'd1cf79ab'c9e3b398'03f2f6af'40f34326'7298b62d'8a0d175b'8baafa2c_u256};

// a / d with an error of less than 2^-254 of it. Up to 15 bits of the quotient
// are lost if it is not normalized first, so `a` is given in twice the width.
LIBC_INLINE DFloat256 div_small(const DFloat256 &a, uint16_t d) {
  UInt<320> m(a.mantissa);
  m <<= 64;
  m.div_uint_half_times_pow_2(d, 0);
  const int shift = cpp::countl_zero(m);
  m <<= static_cast<size_t>(shift);
  m >>= 64;
  return DFloat256(a.sign, a.exponent - shift, UInt<256>(m));
}

// e^x for |x| < 2^11.
//   x = k * log(2) + 2^8 * r with |r| < 2^-9.5,
//   e^x = 2^k * (e^r)^(2^8).
// Relative error: k * log(2) has an error of less than 2^11 * 2^-254, the
// Taylor polynomial of degree 22 one of 2^-209 / 23! < 2^-280, and the 8
// squares make the 2^-252 of its evaluation less than 2^-243. All together less
// than 2^-242.
LIBC_INLINE DFloat256 exp_f256(const DFloat256 &x) {
  constexpr double LOG2_E = 0x1.71547652b82fep+0;
  const double k =
      fputil::nearest_integer(LOG2_E * x.template as<double, false>());
  DFloat256 r = fputil::quick_add(x, fputil::quick_mul(DFloat256(-k), LOG_2));
  r.exponent -= 8;
  const DFloat256 one(1.0);
  DFloat256 p = one;
  for (uint16_t n = 22; n > 0; --n)
    p = fputil::quick_add(one, div_small(fputil::quick_mul(p, r), n));
  for (int i = 0; i < 8; ++i)
    p = fputil::quick_mul(p, p);
  p.exponent += static_cast<int>(k);
  return p;
}

} // namespace dfloat256_internal

} // namespace math

} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_MATH_EXP_DFLOAT256_H
