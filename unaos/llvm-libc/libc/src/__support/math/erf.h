//===-- Implementation header for erf ---------------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_MATH_ERF_H
#define LLVM_LIBC_SRC___SUPPORT_MATH_ERF_H

#include "exp_dfloat256.h"
#include "src/__support/FPUtil/FEnvImpl.h"
#include "src/__support/FPUtil/FPBits.h"
#include "src/__support/FPUtil/PolyEval.h"
#include "src/__support/FPUtil/double_double.h"
#include "src/__support/FPUtil/dyadic_float.h"
#include "src/__support/FPUtil/except_value_utils.h"
#include "src/__support/FPUtil/multiply_add.h"
#include "src/__support/common.h"
#include "src/__support/integer_literals.h"
#include "src/__support/macros/config.h"
#include "src/__support/macros/optimization.h"

namespace LIBC_NAMESPACE_DECL {

namespace math {

namespace erf_internal {

using dfloat256_internal::DFloat256;
using fputil::DoubleDouble;
using LIBC_NAMESPACE::operator""_u256;

// erf(c + h) = a[0] + h * a[1] + h^2 * a[2] + ... for |h| <= 2^-5: the Taylor
// polynomial of degree 13 at c.
struct ErfPiece {
  DoubleDouble a[4];
  double b[10]; // a[4] to a[13]
};

// Pieces for c = 1/16, 2/16, ..., 6. Every number is the exact one, computed
// with MPFR with 1500 bits, rounded to nearest: a[0] = erf(c), and with
// g(x) = 2 / sqrt(pi) * e^(-x^2), a[k] = g^(k - 1)(c) / k!, where
// g^(k + 1) = -2 * (x * g^(k) + k * g^(k - 1)).
LIBC_INLINE_VAR constexpr ErfPiece ERF_PIECES[96] = {
    {{{0x1.4c35c43362a08p-58, 0x1.207d480e90658p-4},
      {-0x1.211c711d809fep-54, 0x1.1fbd27cdc72d3p+0},
      {0x1.211c711d809fep-58, -0x1.1fbd27cdc72d3p-4},
      {0x1.e79b409e0efc6p-57, -0x1.7ca791fd8f7e7p-2}},
     {0x1.1efd545de8a86p-5, 0x1.c532b7bbe615ap-4, -0x1.7da7bce15a3fcp-7,
      -0x1.ac35a97d212dfp-6, 0x1.7ca8c4cc3aa58p-9, 0x1.4a6890ae20829p-8,
      -0x1.2fbb5bd5d79f3p-11, -0x1.ad154d3a8945ap-11, 0x1.93eab1df5a7fp-14,
      0x1.e035c6a67513ep-14}}, // 1/16
    {{{0x1.d0b6d6493e0f4p-57, 0x1.1f5e1a35c3b89p-3},
      {0x1.ce6909ad6a1e7p-55, 0x1.1c62fa1e869b6p+0},
      {-0x1.ce6909ad6a1e7p-58, -0x1.1c62fa1e869b6p-3},
      {-0x1.551eb1fff99d5p-59, -0x1.6f552dbcc3336p-2}},
     {0x1.196c9cd8dfdf2p-4, 0x1.aaba623e123f5p-4, -0x1.734ea69c583cdp-6,
      -0x1.89258e7894528p-6, 0x1.6f681c0bf0754p-8, 0x1.27933524903cep-8,
      -0x1.22d310b9a8598p-10, -0x1.75b71d3eb2d75p-11, 0x1.7fa84ef3d715bp-13,
      0x1.96df1764be37p-14}}, // 2/16
    {{{0x1.48d48536c61e3p-57, 0x1.ac45e37fe2526p-3},
      {0x1.979a52f906b4cp-54, 0x1.16e2d7093cd8cp+0},
      {0x1.9c98838a75f0ep-57, -0x1.a254428ddb453p-3},
      {-0x1.1f650c2582806p-59, -0x1.59b3da8e1e176p-2}},
     {0x1.988648fe88219p-4, 0x1.803427310d199p-4, -0x1.09e7bce5592c9p-5,
      -0x1.516b205318414p-6, 0x1.038d3f3a16b57p-7, 0x1.e19d52695ad58p-9,
      -0x1.9542e7ed016bbp-10, -0x1.1f9b6e46412d2p-11, 0x1.0796a08b4da97p-12,
      0x1.2610d97a43da7p-14}}, // 3/16
    {{{-0x1.bee921fa4172bp-56, 0x1.1af54e232d609p-2},
      {-0x1.3e41778d4b1eep-55, 0x1.0f5d1602f7e41p+0},
      {0x1.3e41778d4b1eep-57, -0x1.0f5d1602f7e41p-2},
      {-0x1.4659cf983ed8ap-56, -0x1.3c974458cbdf6p-2}},
     {0x1.040e8a6d82e53p-3, 0x1.47e5cfee40de4p-4, -0x1.4c0b253ea77ffp-5,
      -0x1.08d946cdc453bp-6, 0x1.3db6ffa1b5d39p-7, 0x1.5562355508fddp-9,
      -0x1.e5ffdcfcb6b25p-10, -0x1.6689e5c85a431p-12, 0x1.357bf743727c7p-12,
      0x1.35477c157daf4p-15}}, // 4/16
    {{{-0x1.a72e51e19194bp-59, 0x1.5da9f415ff23fp-2},
      {-0x1.f17d49717adf9p-54, 0x1.05fd3ecbec298p+0},
      {-0x1.9223643226689p-56, -0x1.477c8e7ee733dp-2},
      {0x1.c06e6c21c12a9p-56, -0x1.1917b60acab73p-2}},
     {0x1.322a728d4ed12p-3, 0x1.04c50a9cd2c12p-4, -0x1.7ce764eeddd86p-5,
      -0x1.68aac5801171dp-7, 0x1.62aa895f51cd3p-7, 0x1.6c003c3cedb0dp-10,
      -0x1.079502dbbb32ap-9, -0x1.d9c7cbb792f9cp-14, 0x1.45a995b165d9cp-12,
      0x1.0c04e89c2ebf5p-20}}, // 5/16
    {{{-0x1.1671c021d14c4p-56, 0x1.9dd0d2b721f39p-2},
      {0x1.dff29f5ad8117p-60, 0x1.f5f0cdaf15313p-1},
      {-0x1.0b3fafbc21107p-56, -0x1.78749a434fe4ep-2},
      {0x1.c6819a3e73734p-59, -0x1.e106c51d1ef9dp-3}},
     {0x1.5529abcd00677p-3, 0x1.7488b8a7f1ba8p-5, -0x1.9a7945cd872e3p-5,
      -0x1.65c10b8389541p-8, 0x1.709ab615c2e0bp-7, 0x1.0422b5690e406p-13,
      -0x1.075688ffec33bp-9, 0x1.e96ba06915f56p-14, 0x1.378ce809e6918p-12,
      -0x1.19d58b35e6c37p-15}}, // 6/16
    {{{-0x1.7ff0a3296d9ccp-56, 0x1.db081ce6e2a48p-2},
      {0x1.44f2832f90a99p-55, 0x1.dd167c4cf9d2ap-1},
      {-0x1.c5432c99e945ep-60, -0x1.a173acc35a985p-2},
      {-0x1.f6123bf479b63p-57, -0x1.889a80f4ad955p-3}},
     {0x1.6c2eea0d17b39p-3, 0x1.b0645438e5d17p-6, -0x1.a3fd9fcbb6d6dp-5,
      0x1.060b78c935b8ep-13, 0x1.678b51a9c4b0ap-7, -0x1.1e03bfc8eebb3p-10,
      -0x1.e653535caaab8p-10, 0x1.55f31366d2908p-12, 0x1.0dcf14425c724p-12,
      -0x1.098913ae5497bp-14}}, // 7/16
    {{{0x1.5e809f1a31a28p-56, 0x1.0a7ef5c18edd2p-1},
      {0x1.4c081d7f495p-55, 0x1.c1efca49a5011p-1},
      {-0x1.4c081d7f495p-56, -0x1.c1efca49a5011p-2},
      {0x1.cd4fec55cf2p-57, -0x1.2bf531866e00cp-3}},
     {0x1.76f27de80980ep-3, 0x1.dfeeb5a3e3346p-8, -0x1.99f13b26a7676p-5,
      0x1.623c617f0f515p-8, 0x1.493d480930d14p-7, -0x1.1c1645ee62c3cp-9,
      -0x1.9b6f2543cb46cp-10, 0x1.04c10aa85c4bdp-11, 0x1.9bca40e3c05b8p-13,
      -0x1.658951157f288p-14}}, // 8/16
    {{{0x1.9534a3b5bd215p-55, 0x1.25b8a88b6dd7fp-1},
      {0x1.fad8c0ef6faecp-56, 0x1.a5074e215762p-1},
      {-0x1.1d19ec86aed25p-56, -0x1.d9a837e5824e4p-2},
      {0x1.74c230d5c549cp-60, -0x1.9c41d1d5fae55p-4}},
     {0x1.75bebc1b18d1cp-3, -0x1.6410ad9332666p-7, -0x1.7df8890b11fa7p-5,
      0x1.4a54816d3608ap-7, 0x1.18f36eb18f3d7p-7, -0x1.8d661c030e173p-9,
      -0x1.3628ede23de1dp-10, 0x1.438eb2b3c46d1p-11, 0x1.fd3c13df9426fp-14,
      -0x1.991b8668d446ap-14}}, // 9/16
    {{{-0x1.f25f4f6fdf70bp-56, 0x1.3f196dcd0f135p-1},
      {-0x1.3bda1314b1d68p-55, 0x1.86e9694134b9ep-1},
      {-0x1.d4bda09886cfap-58, -0x1.e8a3c39181e85p-2},
      {0x1.707e6b9824cf9p-59, -0x1.c8105021682e3p-5}},
     {0x1.6963c8a39d692p-3, -0x1.c1242dfffc503p-6, -0x1.52b2668e8627dp-5,
      0x1.c7cd9c1ca7367p-7, 0x1.b62f4a7484034p-8, -0x1.dc3b46fdc32b4p-9,
      -0x1.81148d81da2abp-11, 0x1.63796d17c397ep-11, 0x1.55121d5901343p-15,
      -0x1.a17211d2c836ep-14}}, // 10/16
    {{{0x1.8eef7012e8df5p-56, 0x1.569243d2b3a9bp-1},
      {-0x1.dba6493354c66p-58, 0x1.681ff24b4ab04p-1},
      {-0x1.ae3f6b6b2d6dep-56, -0x1.ef2bed2786b25p-2},
      {-0x1.0ff7bffdd8f86p-61, -0x1.a4254557d722fp-7}},
     {0x1.532415c267962p-3, -0x1.558b4c55a835cp-5, -0x1.1b7ad5b777f1bp-5,
      0x1.1201d3bd0e758p-6, 0x1.2995e3a88a89p-8, -0x1.0294c3e93cdbp-8,
      -0x1.159644a564e28p-12, 0x1.63daf9b385638p-11, -0x1.3beeb4a38da7cp-15,
      -0x1.80c5178bbbb76p-14}}, // 11/16
    {{{0x1.b1432f2cbc455p-55, 0x1.6c1c9759d0e5fp-1},
      {-0x1.8bd386a7ba3f6p-55, 0x1.492e42d78d2c5p-1},
      {0x1.46f527ee5d7c4p-58, -0x1.edc5644353c27p-2},
      {0x1.f03b4c75b2563p-60, 0x1.b6e8591f66e5bp-6}},
     {0x1.349b5eaa14598p-3, -0x1.b42a1890ce411p-5, -0x1.b8477966b3381p-6,
      0x1.2e0afb0bb961ep-6, 0x1.2db332f9e64d4p-9, -0x1.04105cd6d527ep-8,
      0x1.86234ec3372d9p-13, 0x1.4725abcb993b6p-11, -0x1.bd5eea735c608p-14,
      -0x1.3db33dbe2237ep-14}}, // 12/16
    {{{0x1.66cf14bcad032p-56, 0x1.7fb9bfaed8078p-1},
      {-0x1.7378e2c70325dp-56, 0x1.2a8dcede3673bp-1},
      {0x1.add23841b28ebp-56, -0x1.e5267029187cp-2},
      {-0x1.7a992e13fab5fp-60, 0x1.fe0796bb9d05ap-5}},
     {0x1.0fa23021ad0acp-3, -0x1.fa21ebca76761p-5, -0x1.31546d5c4edb4p-6,
      0x1.37e5469efb7a6p-6, 0x1.097966e2e87e3p-13, -0x1.e82ab020887a7p-9,
      0x1.318270c11b2d8p-11, 0x1.12652e433d763p-11, -0x1.4dc9bd651794dp-13,
      -0x1.c44113894718fp-15}}, // 13/16
    {{{-0x1.27912dd352f8bp-55, 0x1.91724951b8fc6p-1},
      {0x1.098a511a778e7p-56, 0x1.0cab61f084b93p-1},
      {-0x1.e85906f7289cap-56, -0x1.d62beb64e8441p-2},
      {0x1.9b07e5cafd68dp-60, 0x1.7c9d756a115bbp-4}},
     {0x1.cc60567d78c2bp-4, -0x1.1350f4b222ac7p-4, -0x1.53bb4a5af4fbep-7,
      0x1.30ac21937fa54p-6, -0x1.e3f4d17a9ac97p-10, -0x1.aae22e15f782dp-9,
      0x1.d6e44e4c09455p-11, 0x1.9900077d94d8ap-12, -0x1.94ae412712f8bp-13,
      -0x1.e70fe4fe69605p-16}}, // 14/16
    {{{0x1.a558a46df5f67p-57, 0x1.a1551a16aaeafp-1},
      {-0x1.ddcbaf85587b9p-57, 0x1.dfca26f5bbf88p-2},
      {-0x1.200885b97e861p-56, -0x1.c1cd84866038fp-2},
      {-0x1.f162e7575e092p-58, 0x1.e4c9975da0987p-4}},
     {0x1.747e31bf47af3p-4, -0x1.1d1f00109e42ap-4, -0x1.47654175ceb42p-9,
      0x1.1a817c594b8cbp-6, -0x1.cb8acd699cca6p-9, -0x1.57b72bf874db6p-9,
      0x1.24493dca8b643p-10, 0x1.f556774c6a909p-13, -0x1.b09ec5c7fe756p-13,
      -0x1.09bd19f2510c4p-18}}, // 15/16
    {{{-0x1.c97f778122797p-56, 0x1.af767a741088bp-1},
      {-0x1.086a09f735b33p-56, 0x1.a911f096fbc26p-2},
      {0x1.086a09f735b33p-56, -0x1.a911f096fbc26p-2},
      {0x1.4a1d480bb8667p-58, 0x1.1b614b0f52819p-3}},
     {0x1.1b614b0f52819p-4, -0x1.1b614b0f52819p-4, 0x1.2e45a565ad57p-8,
      0x1.f096fd702f0efp-7, -0x1.391146bb981a2p-8, -0x1.ee30d995fae39p-10,
      0x1.4176c4374eb1ep-10, 0x1.66b6afbde3cc2p-14, -0x1.a38bca0efc115p-13,
      0x1.3a035a7960672p-16}}, // 16/16
    {{{-0x1.322c1148e0d48p-55, 0x1.bbef0fbde6221p-1},
      {0x1.6eb826a9df857p-58, 0x1.75a91a7f4d2edp-2},
      {0x1.7a5c56eb82824p-58, -0x1.8d03ac274201cp-2},
      {-0x1.863eca74c6f36p-58, 0x1.3954778d6a0dfp-3}},
     {0x1.88e0f7b183fc6p-5, -0x1.0f7c15f75ee13p-4, 0x1.5e22cfa1aab51p-7,
      0x1.9ad28c5557c22p-7, -0x1.704ec5d29fc83p-8, -0x1.23360304f19bap-10,
      0x1.43ca3fcdf057ap-10, -0x1.dcb97a9e067eep-15, -0x1.735e26c243666p-13,
      0x1.360c3b0b7530cp-15}}, // 17/16
    {{{-0x1.ab76d4cba3d05p-57, 0x1.c6dad2829ec62p-1},
      {0x1.7bcd0125a8155p-56, 0x1.45e99bcbb7915p-2},
      {-0x1.5a350a52e8cp-59, -0x1.6ea6cf452e838p-2},
      {0x1.3217e2578c80ep-58, 0x1.4cb3cf0aa0b9bp-3}},
     {0x1.ca5083167a246p-6, -0x1.f65d15f1cf8d7p-5, 0x1.fd1c6c11eda72p-7,
      0x1.3acc78420e9d3p-7, -0x1.8b43c43f205b7p-8, -0x1.79b04d104b47ap-12,
      0x1.2e527649b7b04p-10, -0x1.731a0a163486bp-13, -0x1.28de96372169p-13,
      0x1.9edd4cdd5c251p-15}}, // 18/16
    {{{0x1.4fca6318dfee9p-55, 0x1.d0580b2cfd249p-1},
      {-0x1.ca89d2d78fba4p-57, 0x1.1a0dc51a9934dp-2},
      {-0x1.5f7c55a00552dp-57, -0x1.4ef05a0f95eebp-2},
      {-0x1.fb8fa099768bp-57, 0x1.5648b5dc47417p-3}},
     {0x1.40fbaba44504cp-7, -0x1.c0db89d0a41a4p-5, 0x1.388c3ec056942p-6,
      0x1.aecb7463cf446p-8, -0x1.8bca53327e075p-8, 0x1.4add4a8239f4bp-12,
      0x1.05ce4abd0ff4fp-10, -0x1.183f198a0ba0dp-12, -0x1.9cd1a9b1691d3p-14,
      0x1.d303630597a0fp-15}}, // 19/16
    {{{-0x1.fcec4afb974d9p-55, 0x1.d8865d98abe01p-1},
      {-0x1.e950836901024p-61, 0x1.e4652fadcb6b2p-3},
      {-0x1.d9c5b5bbcbebdp-57, -0x1.2ebf3dcc9f22fp-2},
      {0x1.fd5e26cacfa49p-60, 0x1.571d01c5c56bep-3}},
     {-0x1.93a9a7bb7ed94p-8, -0x1.8281ce0b34fa4p-5, 0x1.5d0003af70568p-6,
      0x1.db43c97264485p-9, -0x1.75672cebadac5p-8, 0x1.cc22555d6cd4ep-11,
      0x1.a0074f860d925p-11, -0x1.53b177f074426p-12, -0x1.ba66102895704p-15,
      0x1.d4520093cdd9ep-15}}, // 20/16
    {{{-0x1.f71e8254d11a9p-55, 0x1.df85ea8db188ep-1},
      {-0x1.973e73caa1edep-59, 0x1.9cb5bd549b111p-3},
      {-0x1.74bf040305bbfp-58, -0x1.0ed7443f85c33p-2},
      {0x1.beb86d9e2aad7p-59, 0x1.5066cda84bba9p-3}},
     {-0x1.419fa10b6ed7dp-6, -0x1.3f41761d5a941p-5, 0x1.6d1d724baaae4p-6,
      0x1.e377f5703f7ffp-11, -0x1.4cc916ad63c27p-8, 0x1.553ef0d12719fp-10,
      0x1.26240f5597eep-11, -0x1.6bbf0fffb70d1p-12, -0x1.320cf628b824bp-17,
      0x1.a9d4850a5974bp-15}}, // 21/16
    {{{0x1.8b62674f8989p-57, 0x1.e5768c3b4a3fcp-1},
      {0x1.c317415c2c6e1p-59, 0x1.5ce595c455b0ap-3},
      {0x1.93c0062142e8bp-59, -0x1.dfbbadedf5d2ep-3},
      {-0x1.2cc89c2f4db3dp-57, 0x1.4374d82e04c67p-3}},
     {-0x1.f3b8d52d35665p-6, -0x1.f572c4c8c7b0cp-6, 0x1.6b16f52c58b2bp-6,
      -0x1.73ffa9b859606p-10, -0x1.1740474706a1cp-8, 0x1.9da3d48ffd0a3p-10,
      0x1.534f6c4dc679bp-12, -0x1.6392df39d614dp-12, 0x1.e13333b2abeefp-16,
      0x1.5e43917418c74p-15}}, // 22/16
    {{{0x1.2c5bd7ce1388bp-55, 0x1.ea7730ed0bbb9p-1},
      {0x1.aa0c5e788ed5fp-57, 0x1.24a7b84d38971p-3},
      {-0x1.238e3e6a6a9c6p-60, -0x1.a4b118ef01593p-3},
      {0x1.a8f8fff23f4dbp-59, 0x1.319c7a75f9187p-3}},
     {-0x1.3db5bed47faf6p-5, -0x1.7019bda6c2fddp-6, 0x1.59d3aa402c32ep-6,
      -0x1.b324eab9c87a9p-9, -0x1.b4774d37d0dd7p-9, 0x1.c01377485a844p-10,
      0x1.a5db5f627b4cdp-14, -0x1.40d9c429b88a4p-12, 0x1.e720d9229b5e6p-15,
      0x1.fc8295a916c12p-16}}, // 23/16
    {{{-0x1.385e445f2c96dp-55, 0x1.eea5557137aep-1},
      {-0x1.2203197eea764p-59, 0x1.e723726b824a9p-4},
      {0x1.6cc1298f97ec5p-57, -0x1.6d5a95d0a1b7fp-3},
      {-0x1.53d72434b36fap-58, 0x1.1c2a02beb6ab8p-3}},
     {-0x1.6d5a95d0a1b7fp-5, -0x1.e723726b824a9p-7, 0x1.3ca3d72c47e3bp-6,
      -0x1.36d73a61dbabfp-8, -0x1.35ae4e395fa0cp-9, 0x1.c0380c3978d47p-10,
      -0x1.85b5f522cea21p-14, -0x1.0acef87389254p-12, 0x1.45db0652058b6p-14,
      0x1.2d3d58b8fbd36p-16}}, // 24/16
    {{{-0x1.7efe429672266p-58, 0x1.f21c9f12f0677p-1},
      {0x1.c6acd40cee35p-58, 0x1.92470a61b6965p-4},
      {-0x1.033705aa1a197p-57, -0x1.3a47801c56a57p-3},
      {-0x1.686e281ba1d91p-57, 0x1.0453f90d3bd35p-3}},
     {-0x1.8a7c6a239217bp-5, -0x1.075c088031ee3p-7, 0x1.16f9c9c127b8p-6,
      -0x1.74c2fc9bdfe97p-8, -0x1.760c522bd5bebp-10, 0x1.a3cdb656adb43p-10,
      -0x1.02c3c1ab0b16dp-12, -0x1.92892013c6fc1p-13, 0x1.6e7b2690fe5bcp-14,
      0x1.970751c28edbfp-18}}, // 25/16
    {{{-0x1.3a1ee1406c356p-56, 0x1.f4f693b67bd77p-1},
      {0x1.31c41d17378e2p-60, 0x1.499d478bca735p-4},
      {-0x1.f86f57a2dd238p-59, -0x1.0bcfca21947dbp-3},
      {0x1.a26bf7b6487cbp-58, 0x1.d6631e1a28e9ep-4}},
     {-0x1.974c03686729dp-5, -0x1.17d430bd57df4p-9, 0x1.d857f2c4bc9b6p-7,
      -0x1.954ab0f57a01ep-8, -0x1.2e43eef270fc5p-11, 0x1.71cd78555df62p-10,
      -0x1.75457224274f8p-12, -0x1.07892ddcb78e9p-13, 0x1.70f93e04bd30dp-14,
      -0x1.1e9ab9843baf7p-18}}, // 26/16
    {{{0x1.c33a329423946p-55, 0x1.f74a6d9a38383p-1},
      {-0x1.446051f6fef83p-58, 0x1.0bf97e95f2a64p-4},
      {-0x1.b93aeb5e637a4p-59, -0x1.c435059d09788p-4},
      {0x1.64513fb76cf23p-58, 0x1.a3687c1eaf1adp-4}},
     {-0x1.9647a30b16824p-5, 0x1.6981061dfbb09p-9, 0x1.7e8755da4704p-7,
      -0x1.9be731fdab95dp-8, 0x1.3a95ae0a75546p-13, 0x1.319f780e962d7p-10,
      -0x1.b88dd51a4f7afp-12, -0x1.037f168a8e0c6p-14, 0x1.53fc5e85f1d16p-14,
      -0x1.9d5bf31769ab7p-17}}, // 27/16
    {{{0x1.8b55ef493fce7p-56, 0x1.f92d077f8d56dp-1},
      {0x1.cba9ea60ed019p-59, 0x1.b055303221015p-5},
      {0x1.db96a5d6613d4p-59, -0x1.7a4a8a2bdce13p-4},
      {0x1.48a122dd751cp-58, 0x1.7148c3d57c312p-4}},
     {-0x1.8a0da54306154p-5, 0x1.b22257dd01249p-8, 0x1.25b378c92a6cp-7,
      -0x1.8d10fb6b8006fp-8, 0x1.7ec1d1d8d3387p-11, 0x1.d4cf0ad2e6ca3p-11,
      -0x1.d041eea2258aep-12, -0x1.6d70cffe71229p-18, 0x1.2007a6d7935c6p-14,
      -0x1.294d49e1a631dp-16}}, // 28/16
    {{{-0x1.ae61bd9db1babp-55, 0x1.fab0dd89d1309p-1},
      {0x1.e4f9cfc8c2382p-59, 0x1.5a08e85af27ep-5},
      {-0x1.b782644df002ep-58, -0x1.399812926bc23p-4},
      {0x1.08fa5a48313dbp-60, 0x1.4140efb719cbp-4}},
     {-0x1.7535a61a4193dp-5, 0x1.374c88c7e6abdp-7, 0x1.a40709e010e77p-8,
      -0x1.6dc078888efa7p-8, 0x1.2ee6d200993afp-10, 0x1.44f175e22a161p-11,
      -0x1.c2fb051c92966p-12, 0x1.523035ed39813p-15, 0x1.bc7b6663f109ap-15,
      -0x1.574549f41500dp-16}}, // 29/16
    {{{0x1.15ded88667618p-55, 0x1.fbe61eef4cf6ap-1},
      {0x1.a3b0b09d34761p-59, 0x1.12ceb37ff9bc3p-5},
      {-0x1.92eb4b26c25d6p-59, -0x1.01a1c847fa207p-4},
      {0x1.822bc622c2f01p-60, 0x1.143d1c6f4f093p-4}},
     {-0x1.5a316520b81bap-5, 0x1.779b1e57043ccp-7, 0x1.0d099c7b29ddep-8,
      -0x1.42fcbaa85e8aap-8, 0x1.76ff57db443cap-10, 0x1.7bda79657b833p-12,
      -0x1.991c209f22659p-12, 0x1.353eeafcf9fccp-14, 0x1.2e9cb5a4b81e1p-15,
      -0x1.5d07bf672bc0cp-16}}, // 30/16
    {{{-0x1.2c33d88729e43p-55, 0x1.fcdacca0bfb73p-1},
      {-0x1.d940a504353b9p-61, 0x1.b1160991ff737p-6},
      {-0x1.d625808fb1b92p-62, -0x1.a38d59456f77dp-5},
      {0x1.22b86f5e34861p-61, 0x1.d5bd91b6b0123p-5}},
     {-0x1.3b35dcbc80146p-5, 0x1.9d76b0a0535c7p-7, 0x1.14c887a83a0e6p-9,
      -0x1.117f42cc6e9f4p-8, 0x1.9b477bdad8e0bp-10, 0x1.1d219fb0e1bc9p-13,
      -0x1.5bb59d3ca6abfp-12, 0x1.8ca373c577165p-14, 0x1.4a9b743f9c2bcp-16,
      -0x1.424a8a85a2238p-16}}, // 31/16
    {{{0x1.972801904b9a3p-56, 0x1.fd9ae142795e3p-1},
      {0x1.b47becf12c4e4p-61, 0x1.529b9e8cf9a1ep-6},
      {-0x1.b47becf12c4e4p-60, -0x1.529b9e8cf9a1ep-5},
      {0x1.fd3b3f195e5b5p-60, 0x1.8b0ae3a478923p-5}},
     {-0x1.1a2c59757ab19p-5, 0x1.ace7404c2b226p-7, 0x1.e1935ea65d58p-12,
      -0x1.bae0ab9d91458p-9, 0x1.a11434425e8e8p-10, -0x1.a46c56b1bf347p-15,
      -0x1.13917bd98236ap-12, 0x1.b3399158e1fdap-14, 0x1.5efa63f686f78p-18,
      -0x1.1082811096fep-16}}, // 32/16
    {{{-0x1.8a555000387f8p-57, 0x1.fe307f2b503dp-1},
      {-0x1.88abd7f4be982p-60, 0x1.06ae13b0d3255p-6},
      {-0x1.0b0ec94b9b732p-59, -0x1.0ee3844e59be7p-5},
      {0x1.b6a1f18c2b049p-60, 0x1.48b127f8ed8a5p-5}},
     {-0x1.f155b4e7d8c3bp-6, 0x1.aa2c0753d569ap-7, -0x1.bbf7e2795837bp-11,
      -0x1.5478d784d271cp-9, 0x1.8eae08cdf9547p-10, -0x1.92946556037e5p-13,
      -0x1.90f27ae615128p-13, 0x1.b076b7853882ep-14, -0x1.b2906ef1a5f9dp-18,
      -0x1.a2f6681d17108p-17}}, // 33/16
    {{{-0x1.e3333d8f7d98cp-58, 0x1.fea4218d6594ap-1},
      {-0x1.41864737c78ffp-61, 0x1.94624e78e0fafp-7},
      {0x1.959eabab4408fp-60, -0x1.ada873606f0aap-6},
      {-0x1.676a23fd5394p-61, 0x1.0ea475da3be7fp-5}},
     {-0x1.afe553fa44f4p-6, 0x1.9973b489fa221p-7, -0x1.dd78ee1541166p-10,
      -0x1.ea03bb2493671p-10, 0x1.6aa2c0b920d39p-10, -0x1.2fdb2fcf76069p-12,
      -0x1.01788a2adcda8p-13, 0x1.8dd7aaa44262bp-14, -0x1.f70c69dddafe1p-17,
      -0x1.1c63c54b0b82p-17}}, // 34/16
    {{{-0x1.b27cf5025d1c8p-58, 0x1.fefcce6813974p-1},
      {0x1.3780d6e7eb35p-61, 0x1.34d7dbc76d7e5p-7},
      {0x1.969629e4ad7c2p-61, -0x1.51cc18621fc23p-6},
      {0x1.9c8f65efdf44p-61, 0x1.b925a99886bb7p-6}},
     {-0x1.71e7d408c8c6fp-6, 0x1.7ea58080a81efp-7, -0x1.46eb9d203e071p-9,
      -0x1.403333682fa5ep-10, 0x1.3b37d5bd14a4p-10, -0x1.6be130822dbdfp-12,
      -0x1.03d4bcdafe93p-14, 0x1.55848476c7d88p-14, -0x1.5492bf34225ddp-16,
      -0x1.3823d42b94abfp-18}}, // 35/16
    {{{0x1.f142071432025p-56, 0x1.ff404760319b4p-1},
      {-0x1.6eec3c35c7ed7p-63, 0x1.d4143a9dfe965p-8},
      {0x1.273270ef203acp-60, -0x1.074b60f8df349p-6},
      {-0x1.562c7c39c803ap-60, 0x1.63ef61e824425p-6}},
     {-0x1.38a98327890e6p-6, 0x1.5d3b17bbe0f22p-7, -0x1.7cae0d45b1a6ap-9,
      -0x1.5f8313b6fdd59p-11, 0x1.0602e33b9ef4ap-10, -0x1.8352cd05696b8p-12,
      -0x1.80c1330a27b22p-17, 0x1.11321ce0dc8f3p-14, -0x1.7ca5429a38511p-16,
      -0x1.65937983af9a4p-20}}, // 36/16
    {{{0x1.0a87238cea4f9p-56, 0x1.ff733814af88cp-1},
      {-0x1.5f184847ca665p-62, 0x1.5ff2750fe782p-8},
      {0x1.95f4139302064p-61, -0x1.96f0575a63ae5p-7},
      {-0x1.6ea8799802c69p-62, 0x1.1c5a643f04363p-6}},
     {-0x1.04f5caaf2196fp-6, 0x1.382a146afb9d2p-7, -0x1.95cab93aa68d2p-9,
      -0x1.d2fd90fe62928p-13, 0x1.9f50fb94c0b82p-11, -0x1.7d7378074399bp-12,
      0x1.cc0c9cba01378p-16, 0x1.92a3a2947141ep-15, -0x1.7c1278765d4e1p-16,
      0x1.5a72fdf6bead9p-20}}, // 37/16
    {{{-0x1.08b1ca6e97f8p-56, 0x1.ff9960f3eb327p-1},
      {0x1.21b463b8e3ap-62, 0x1.06918b6355624p-8},
      {-0x1.6018d9ae3937fp-63, -0x1.37ccd585f564bp-7},
      {-0x1.49d31f93b3e91p-62, 0x1.c1ec102e364f1p-7}},
     {-0x1.ae59615f8eb1ap-7, 0x1.11dae47350ddep-7, -0x1.982b274b81788p-9,
      0x1.0283e0b81b24ap-13, 0x1.377c452e88a9p-11, -0x1.61ec70a692e42p-12,
      0x1.cae81a7d269ecp-15, 0x1.092767732524fp-15, -0x1.5cf9e49762523p-16,
      0x1.a5c9bfe4a433fp-19}}, // 38/16
    {{{0x1.4e830346f6e7fp-62, 0x1.ffb5bdf67fe6fp-1},
      {-0x1.90b93d46321efp-64, 0x1.84ba3004a50dp-9},
      {-0x1.0bcf1ea939753p-62, -0x1.d9c2ea85a927dp-8},
      {-0x1.ab6aa911d3c9bp-62, 0x1.60898536e104ap-7}},
     {-0x1.5eb1c899f0b7p-7, 0x1.d854f73e74c87p-8, -0x1.897719a9d257ep-9,
      0x1.88cdc8b807c97p-12, 0x1.b325a11c1f45ap-12, -0x1.381548f69274p-12,
      0x1.2b1fd05559d5ap-14, 0x1.1ed31cd6fe717p-16, -0x1.29cf594067066p-16,
      0x1.1cea99b618223p-18}}, // 39/16
    {{{0x1.b0cee160116f9p-55, 0x1.ffcaa8f4c9beap-1},
      {0x1.ea3671efbb74ap-63, 0x1.1d83170fbf6fbp-9},
      {-0x1.64c40e6baa51dp-62, -0x1.64e3dcd3af4bap-8},
      {0x1.d0b4c1a3e9bfep-71, 0x1.119da0c46ccb1p-7}},
     {-0x1.1a89b97ceac69p-7, 0x1.90e81283faacep-8, -0x1.6ecdbf67c97f8p-9,
      0x1.1c610bcb9f2f4p-11, 0x1.11551df364bafp-12, -0x1.067178c82ec16p-12,
      0x1.4a84485ac08cp-14, 0x1.58bd113f5a0acp-18, -0x1.d87265f65a35ap-17,
      0x1.3acdbedf3bf9dp-18}}, // 40/16
    {{{0x1.04ed6ff98e45dp-55, 0x1.ffd9f78c7524ap-1},
      {0x1.3c8f5202cb3e9p-64, 0x1.a024365f771bdp-10},
      {-0x1.1acbd089ca341p-62, -0x1.0a9732d5284ddp-8},
      {0x1.e6cb2580fba78p-63, 0x1.a4bf47a43042ap-8}},
     {-0x1.c23802d8a5bb7p-8, 0x1.4f40070668329p-8, -0x1.4c9a2c9dccd04p-9,
      0x1.4f7a50b5bc019p-11, 0x1.18b04eb90c73ap-13, -0x1.a4c3880c0ea6ap-13,
      0x1.4b7b82a86e254p-14, -0x1.0bc762b1be79cp-18, -0x1.589d6f7acee55p-17,
      0x1.357ab639e5604p-18}}, // 41/16
    {{{-0x1.cd963345b5c6dp-58, 0x1.ffe514bbdc197p-1},
      {0x1.092b45493a9e8p-64, 0x1.2ce898809244ep-10},
      {0x1.23f7350fe31p-63, -0x1.8af14828bffa7p-9},
      {-0x1.403be989563b3p-62, 0x1.407fbd18f1201p-8}},
     {-0x1.62d4c6d49c7bp-8, 0x1.146c4b3e28c45p-8, -0x1.267f3bc3eb5a4p-9,
      0x1.64f891b0c9bd5p-11, 0x1.229ef0be9e918p-15, -0x1.4006bb88db24fp-13,
      0x1.3631d47d55298p-14, -0x1.5a7e166eeb7a4p-17, -0x1.c0ce5a29eef4cp-18,
      0x1.16fa2e058d95cp-18}}, // 42/16
    {{{-0x1.ddc0ce3ed8fcbp-55, 0x1.ffed167b12ac2p-1},
      {0x1.438f22895e01dp-66, 0x1.afc85e0f82e12p-11},
      {-0x1.99642b344b293p-64, -0x1.221a9f326bef4p-9},
      {0x1.7dcdfdce97effp-68, 0x1.e3c9aab90bcf4p-9}},
     {-0x1.14b1b98141f21p-8, 0x1.c1c19b9e63d7p-9, -0x1.feac3dbeb5124p-10,
      0x1.63e88178b0e49p-11, -0x1.4441c86c93f7ap-15, -0x1.c8ceebc5fc50cp-14,
      0x1.125b77a79fcb6p-14, -0x1.da7be990bb4aep-17, -0x1.e0199701a7ae1p-19,
      0x1.d229185812437p-19}}, // 43/16
    {{{0x1.9a913686042a3p-55, 0x1.fff2cfb0453d9p-1},
      {0x1.39e15444e9dddp-69, 0x1.3360ccd23db3ap-11},
      {0x1.ca0d458427cdep-65, -0x1.a6a519a114d7p-10},
      {-0x1.7e3dec4cee20ep-63, 0x1.69cf466ccdf62p-9}},
     {-0x1.ab0c273ac263ep-9, 0x1.6935960664d74p-9, -0x1.b2755bfd73556p-10,
      0x1.52b6263f0c0e7p-11, -0x1.7557726380065p-14, -0x1.2abb3cb37d67fp-14,
      0x1.cd592454e7d28p-15, -0x1.09d09f8254931p-16, -0x1.1f87c15445595p-20,
      0x1.68b7ad440ba03p-19}}, // 44/16
    {{{0x1.b96c0ba13851dp-55, 0x1.fff6dee89352ep-1},
      {0x1.727bce1bdfffep-67, 0x1.b23a5a23e421p-12},
      {-0x1.823f8675ccbffp-64, -0x1.315107613c673p-10},
      {-0x1.65e361cef4181p-64, 0x1.0c243329a9ca1p-9}},
     {-0x1.4630116262084p-9, 0x1.1e84d1022e8cbp-9, -0x1.6b41872716325p-10,
      0x1.36edde582b265p-11, -0x1.f7870ebc38e66p-14, -0x1.51ecfdc37801ep-15,
      0x1.711d817e07bc3p-15, -0x1.0ae90d500cdaap-16, 0x1.a85b1e116e0b9p-21,
      0x1.fe73957b859b4p-20}}, // 45/16
    {{{0x1.1379ec5aa630ep-56, 0x1.fff9ba420e834p-1},
      {0x1.8c5e8c1b3532fp-69, 0x1.30538fbb77ecdp-12},
      {0x1.f18e05a638e1bp-66, -0x1.b5781e9d7c647p-11},
      {-0x1.1d35097fee7ap-64, 0x1.89e17c074d373p-10}},
     {-0x1.ed4ac7daea43ep-10, 0x1.c11f27065ca3fp-10, -0x1.2add1ce773e8ep-10,
      0x1.151f7854a4982p-11, -0x1.1c63ff4200387p-13, -0x1.0ec4b7a0e2922p-16,
      0x1.1814499946fc1p-15, -0x1.f1014fd3fb252p-17, 0x1.119cf80980e9dp-19,
      0x1.3eae6af3e1196p-20}}, // 46/16
    {{{0x1.d2c6266b51f27p-56, 0x1.fffbb8f1049c6p-1},
      {-0x1.7e24cc3ac572p-69, 0x1.a740684026555p-13},
      {-0x1.69d73e8135c01p-65, -0x1.36d34c8f1c26ap-11},
      {-0x1.99b78600dea57p-64, 0x1.1eb6e14974a25p-10}},
     {-0x1.714eb8cc0947fp-10, 0x1.5bec08c01b1d7p-10, -0x1.e4621d82dad12p-11,
      0x1.e1b7b564b0e79p-12, -0x1.24564b69716ap-13, 0x1.bf8e3b47f3cc9p-20,
      0x1.8f55a9be0e03dp-16, -0x1.b3b76e620315ap-17, 0x1.713c79eee77a2p-19,
      0x1.3bb092ce1c50cp-21}}, // 47/16
    {{{0x1.eeafa1ecd6cefp-55, 0x1.fffd1ac4135f9p-1},
      {-0x1.7e1d81587040cp-67, 0x1.2408e9ba3327fp-13},
      {0x1.e962102543094p-69, -0x1.b60d5e974cbbep-12},
      {0x1.c006f0c05d21fp-68, 0x1.9db74b1d1dcdep-11}},
     {-0x1.11c85b1e8ff57p-10, 0x1.0a7b5546b5147p-10, -0x1.82f235b05094ep-11,
      0x1.998b47c657967p-12, -0x1.1aa5e236f52b3p-13, 0x1.d2a33c9487ebdp-17,
      0x1.05ff38163998dp-16, -0x1.6a2c7a4c7a4fap-17, 0x1.96c6821168fd5p-19,
      0x1.08f85acf3b805p-23}}, // 48/16
    {{{-0x1.6aa36f86c14ddp-57, 0x1.fffe0e0140857p-1},
      {0x1.7050f50b8f311p-71, 0x1.8fdc1b2dcf7b9p-14},
      {0x1.4cc0408c64cbdp-66, -0x1.322484cf12daap-12},
      {0x1.ffbb5229f45bbp-65, 0x1.27dc1bc6cfef5p-11}},
     {-0x1.9202f465eb421p-11, 0x1.93b4c9746835fp-11, -0x1.30e9e6142fe9bp-11,
      0x1.555b9d5fb4825p-12, -0x1.055983c4ac7abp-13, 0x1.68e6c75a5d068p-16,
      0x1.2d4a50d2829b7p-17, -0x1.1de08b5647c04p-17, 0x1.9110cc775c8c4p-19,
      -0x1.bb3184c7d62c2p-23}}, // 49/16
    {{{0x1.e47f697047cbap-57, 0x1.fffeb3ebb267bp-1},
      {-0x1.3fedc80d9c7aep-71, 0x1.0f9e1b4dd36dfp-14},
      {-0x1.81838eed577p-67, -0x1.a8670aa99a5bcp-13},
      {0x1.3f93844cb4b5fp-66, 0x1.a3737e2a2f2bcp-12}},
     {-0x1.24544f02d2a7ep-11, 0x1.2e7e763d3371bp-11, -0x1.da496e53546cfp-12,
      0x1.176cf6641d8cap-12, -0x1.d2ac6c8cdd1ebp-14, 0x1.aafdbd335f9fcp-16,
      0x1.03f2f284de14cp-18, -0x1.ab2ef5582c7b5p-18, 0x1.6e35d70bd3c3ep-19,
      -0x1.bc99a1e9d0ad2p-22}}, // 50/16
    {{{-0x1.3607959a29d36p-55, 0x1.ffff2436a21dcp-1},
      {0x1.d96e6f01510e8p-73, 0x1.6e2367dc27f95p-15},
      {0x1.f0d77ff15e6d1p-68, -0x1.23c436c36fdabp-13},
      {-0x1.c92e1aece5b55p-66, 0x1.26bf00867a835p-12}},
     {-0x1.a51fb50b15f22p-12, 0x1.c0825378fda08p-12, -0x1.6c3dbfe0cbe4ap-12,
      0x1.c1dd1438378dfp-13, -0x1.94c36a9d7c0f6p-14, 0x1.bf0aab116ca42p-16,
      0x1.6bdbd2f94d9afp-23, -0x1.2b32e8d43f559p-18, 0x1.3a74027955778p-19,
      -0x1.1741186e21d56p-21}}, // 51/16
    {{{0x1.e1e4483ba034bp-55, 0x1.ffff6f9f67e55p-1},
      {-0x1.cbbe2ecd1cfacp-70, 0x1.e9b5e8d00ce77p-16},
      {-0x1.4a7579f958745p-68, -0x1.8de3cd290a7cp-14},
      {-0x1.06d8cf3ea9a24p-67, 0x1.9aa489e3cad21p-13}},
     {-0x1.2c7d5ef053ebp-12, 0x1.490a4d230eab9p-12, -0x1.145464ea2872bp-12,
      0x1.647f721c135ebp-13, -0x1.567479c97cce7p-14, 0x1.b2c3201a66dd9p-16,
      -0x1.38933c0f0c9fap-19, -0x1.8070948011d1bp-19, 0x1.ff3236f426a5p-20,
      -0x1.26552b63b3912p-21}}, // 52/16
    {{{0x1.832540129302ap-55, 0x1.ffffa1de8c582p-1},
      {0x1.f338cf40864d8p-71, 0x1.44f21e49054f2p-16},
      {0x1.914a7a2f4863fp-68, -0x1.0d18811478659p-14},
      {0x1.a52c94c51d456p-67, 0x1.1b964d438f622p-13}},
     {-0x1.a8d7851f26bfp-13, 0x1.ddd6df9b6852dp-13, -0x1.9e52b7aac1644p-13,
      0x1.165b2034fcab2p-13, -0x1.1b75c33326751p-14, 0x1.91a253c42f4e8p-16,
      -0x1.020b498059edbp-18, -0x1.ade63f3082a14p-20, 0x1.89bb0c09c8515p-20,
      -0x1.180c78ce56ea5p-21}}, // 53/16
    {{{-0x1.8b32f44f46b3bp-55, 0x1.ffffc316d9edp-1},
      {0x1.308300923fe4bp-71, 0x1.abe09e9144b5ep-17},
      {0x1.bf1177849a17p-69, -0x1.690585ca91f98p-15},
      {-0x1.63e46f426ab87p-70, 0x1.84522fe8815bcp-14}},
     {-0x1.298f8d45f650ap-13, 0x1.577577885f858p-13, -0x1.330aab77d471cp-13,
      0x1.ac9997dd049bcp-14, -0x1.cc1578b9af656p-15, 0x1.64c530bff5499p-16,
      -0x1.34f0301aa55b8p-18, -0x1.5f92b1610bdc3p-21, 0x1.1e1d7e12793fdp-20,
      -0x1.ef13e0f0bd673p-22}}, // 54/16
    {{{-0x1.c10adf6b19989p-55, 0x1.ffffd8e1a2f22p-1},
      {-0x1.7f19d8ee582e5p-71, 0x1.1783ceac2891p-17},
      {0x1.24e8d9b34f1f3p-71, -0x1.e06a8b37e5b93p-16},
      {0x1.f163b557e657bp-68, 0x1.07978c7b8496bp-14}},
     {-0x1.9d039884f8be5p-14, 0x1.e8d1145e94a54p-14, -0x1.c1f7251172a87p-14,
      0x1.458b9e0854d68p-14, -0x1.6eb05572453f5p-15, 0x1.33045cf65279ep-16,
      -0x1.42c8adf1cd1fdp-18, 0x1.91109b80a7a7ep-27, 0x1.83a9b773281acp-21,
      -0x1.9bcbaf06c70dfp-22}}, // 55/16
    {{{0x1.c9ea52d76dc04p-55, 0x1.ffffe710d565ep-1},
      {-0x1.cbf8fbc2cd5cdp-72, 0x1.6a597219a93dap-18},
      {-0x1.6d8623b58c4edp-70, -0x1.3d0e43d67415ep-16},
      {0x1.2f1897bec3fc8p-73, 0x1.62ccea63cb0c5p-15}},
     {-0x1.1c07721ac7fe5p-14, 0x1.586bafc9b9889p-14, -0x1.46153fb989863p-14,
      0x1.e827fafaa2516p-15, -0x1.1f6304de1316ep-15, 0x1.013525f7fb03fp-16,
      -0x1.377413bec5d3bp-18, 0x1.dd7f3b681270fp-22, 0x1.dc7faa4de456ap-22,
      -0x1.43ea60cc4f9a7p-22}}, // 56/16
    {{{-0x1.9d1bcd6174e99p-55, 0x1.fffff039f9e8fp-1},
      {-0x1.6abd9c029cf89p-75, 0x1.d21397ead99cbp-19},
      {0x1.20c437bc94f36p-71, -0x1.9f19734d29cf9p-17},
      {0x1.d9bc998ad6d89p-71, 0x1.d982bd41d8954p-16}},
     {-0x1.8320fc4836be5p-15, 0x1.e0a1cb1d071f3p-15, -0x1.d384223047b9cp-15,
      0x1.696daf6422bd4p-15, -0x1.bb6e2d311a919p-16, 0x1.a4fcb0ea87efbp-17,
      -0x1.1c940c531c53bp-18, 0x1.7469913f4f763p-21, 0x1.ef4b543f81f48p-23,
      -0x1.e189c29201ffap-23}}, // 57/16
    {{{-0x1.19309ce23aa3ep-58, 0x1.fffff618c3da6p-1},
      {0x1.036e65808a17dp-74, 0x1.296a70f414053p-19},
      {-0x1.558e05fe3e92dp-71, -0x1.0d88765d3224bp-17},
      {-0x1.a2c56b7ddd11dp-72, 0x1.394b1fa67116dp-16}},
     {-0x1.05760ad1bcf9ap-15, 0x1.4c1fe48a5aa68p-15, -0x1.4b98203383ad1p-15,
      0x1.085c0f8220827p-15, -0x1.510a3c05c70ffp-16, 0x1.516554a419344p-17,
      -0x1.f31a25c84a6cfp-19, 0x1.b0737cb186e0ep-21, 0x1.49b56fe56c743p-24,
      -0x1.4fe2824279eacp-23}}, // 58/16
    {{{-0x1.bb06bab98bc7ep-57, 0x1.fffff9d446cccp-1},
      {-0x1.226d93bf88ff6p-80, 0x1.789fb715aae95p-20},
      {-0x1.6bd10bef2db6dp-72, -0x1.5b333cc7f98f1p-18},
      {0x1.d4b6b0ee9d723p-71, 0x1.9b12fdbf90f62p-17}},
     {-0x1.5e06923144d7p-16, 0x1.c6a071925631dp-16, -0x1.d178cb0388a82p-16,
      0x1.7e29d33ac92b6p-16, -0x1.f9203429ba9ffp-17, 0x1.094dadeee395cp-17,
      -0x1.a771cf3589991p-19, 0x1.b8fd1c29c263fp-21, -0x1.cc850aaad7c6cp-26,
      -0x1.b0362da53df0ap-24}}, // 59/16
    {{{0x1.85edd0395f475p-55, 0x1.fffffc2f171e3p-1},
      {0x1.0aed0951e078dp-75, 0x1.d9371e2ff7c35p-21},
      {0x1.17071d0cf63afp-75, -0x1.bba3ac4cf8472p-19},
      {0x1.90b277bbbe112p-73, 0x1.0b6a7b0f1b586p-17}},
     {-0x1.d06f586093ea7p-17, 0x1.3436bc9fc46f6p-16, -0x1.4357b5546e9f3p-16,
      0x1.110de49c0acdp-16, -0x1.7566beee1bb2fp-17, 0x1.99f5c54c5ea75p-18,
      -0x1.5d6903bb02d1p-19, 0x1.a0431133a7b2dp-21, -0x1.833324e429526p-24,
      -0x1.ec7d23a1cdfffp-25}}, // 60/16
    {{{-0x1.d230252d68f25p-56, 0x1.fffffda86faa9p-1},
      {-0x1.e339871c01768p-75, 0x1.26f9df8519bd7p-21},
      {-0x1.e36d2b394e9b1p-73, -0x1.1926290adc888p-19},
      {0x1.fa7d21e4a94ap-72, 0x1.5900c02d97304p-18}},
     {-0x1.3166de6a8c64p-17, 0x1.9dfcc328729ep-17, -0x1.bcab1ed5ec38dp-17,
      0x1.81cd74a57ce17p-17, -0x1.106e95b6bf43dp-17, 0x1.379625a71385fp-18,
      -0x1.1970a5b67012cp-19, 0x1.74761c833476cp-21, -0x1.0864cff42cecep-23,
      -0x1.b83bf917ffb31p-26}}, // 61/16
    {{{-0x1.d2db2ecfe14aep-55, 0x1.fffffe92ced93p-1},
      {0x1.bf15b0bc56aabp-80, 0x1.6ce1aa3fd7bddp-22},
      {-0x1.ec4740cd9cfd5p-76, -0x1.617a9cedd8ffep-20},
      {0x1.dccf3cc927807p-77, 0x1.b95fa39b39f7fp-19}},
     {-0x1.8e1fc41538bd9p-18, 0x1.137172180139ep-17, -0x1.2eb290b1828d4p-17,
      0x1.0d8c35cb01026p-17, -0x1.88856a366325dp-18, 0x1.d25c45f8a9f83p-19,
      -0x1.bbbb8753a480dp-20, 0x1.40016003f88c1p-21, -0x1.20d2ab47c8421p-23,
      -0x1.0aa78b8bd55cfp-28}}, // 62/16
    {{{0x1.db123ed17221dp-55, 0x1.ffffff233ee1dp-1},
      {0x1.0151cf177a911p-77, 0x1.bfd7555a3bd68p-23},
      {0x1.82b37824e3593p-75, -0x1.b8d7f804d2e73p-21},
      {0x1.91997c0fc1fe5p-76, 0x1.17f93e5149289p-19}},
     {-0x1.013b0457d08fap-18, 0x1.6b245d7e1d829p-18, -0x1.98077548c695p-18,
      0x1.7492048ab3cebp-18, -0x1.17506c7b39df8p-18, 0x1.57e94a4c5f5a5p-19,
      -0x1.5709711f3cabcp-20, 0x1.0a0f9569482a8p-21, -0x1.1a9b85dff4dd8p-23,
      0x1.51bfbfe53d3edp-27}}, // 63/16
    {{{0x1.0b2865615db4p-56, 0x1.ffffff7b91176p-1},
      {-0x1.cd75b4828c0cp-81, 0x1.10b1488aeb235p-23},
      {0x1.cd75b4828c0cp-79, -0x1.10b1488aeb235p-21},
      {-0x1.f52c567a69474p-75, 0x1.603a5308c50dap-20}},
     {-0x1.4980e25286cabp-19, 0x1.da5f10dc53b57p-19, -0x1.10505376d0801p-18,
      0x1.fd7c656d671e1p-19, -0x1.88c7af5f0dc2ap-19, 0x1.f42465a91b073p-20,
      -0x1.0475684ebb659p-20, 0x1.ae54ff8450a05p-22, -0x1.021190700479cp-23,
      0x1.2b7c6c451e776p-26}}, // 64/16
    {{{0x1.504f382db4102p-55, 0x1.ffffffb127525p-1},
      {0x1.7fbdd923f82b7p-78, 0x1.4980cb3c80949p-24},
      {0x1.ea432f7777f3ep-76, -0x1.4ea6ce697296fp-22},
      {-0x1.e9c1ca9a3b8b2p-78, 0x1.b771d9b6f07b8p-21}},
     {-0x1.a26c653fad5b8p-20, 0x1.3302bb89379dep-19, -0x1.67f42e5264333p-19,
      0x1.58b4adafb958ep-19, -0x1.10f5767962c5ap-19, 0x1.66ca44250dd07p-20,
      -0x1.84ee0ad7abf19p-21, 0x1.53b60652920e7p-22, -0x1.c09edf21f7464p-24,
      0x1.630626212a78p-26}}, // 65/16
    {{{0x1.70a2bfb068e6fp-55, 0x1.ffffffd169d0cp-1},
      {-0x1.e8bad9967ec2cp-79, 0x1.8b0cfce0579ep-25},
      {0x1.f800b06332b8dp-77, -0x1.976564c75a5afp-23},
      {-0x1.051ea11103b02p-79, 0x1.0fdac559b6f5ep-21}},
     {-0x1.07600ca6e0e9cp-20, 0x1.89ca7745e4767p-20, -0x1.d73aa4e4aaf59p-20,
      0x1.cd9e0d8f2560bp-20, -0x1.7710b613c30dfp-20, 0x1.fc1a0fa573822p-21,
      -0x1.1dd3d347deeb6p-21, 0x1.06740b9513a19p-22, -0x1.774a00b925d73p-24,
      0x1.68745ddaf21ecp-26}}, // 66/16
    {{{0x1.389c0f32ad0f4p-59, 0x1.ffffffe4aed5ep-1},
      {0x1.fa07c18622d49p-80, 0x1.d5f3a8dea7357p-26},
      {0x1.9e3fe16793897p-78, -0x1.ebfb14c9170cp-24},
      {0x1.d35bd7f9d5f1fp-77, 0x1.4d9228525f449p-22}},
     {-0x1.48b536addac5fp-21, 0x1.f48ccf23a68e2p-21, -0x1.3183b6134cf04p-20,
      0x1.31efde2215f01p-20, -0x1.fd9eeb0f18631p-21, 0x1.63414459ae298p-21,
      -0x1.9dda81c133f08p-22, 0x1.8da7d30642544p-23, -0x1.303d957dd368ap-24,
      0x1.4f5e132635219p-26}}, // 67/16
    {{{0x1.23370eca5ca6ap-60, 0x1.fffffff01a8b6p-1},
      {-0x1.7c5d6c7140f8p-81, 0x1.155a09065d4f7p-26},
      {-0x1.ebdcbcc7aaf88p-79, -0x1.26afa996c3246p-24},
      {-0x1.c65708058ae02p-77, 0x1.95ea6fdffb3afp-23}},
     {-0x1.96ba7366c000ep-22, 0x1.3b468019bd292p-21, -0x1.8868e1d27f2d6p-21,
      0x1.916e92305502ap-21, -0x1.566f01cad15b6p-21, 0x1.eab4e6fa86d63p-22,
      -0x1.2758b2a0beedcp-22, 0x1.27d982a66f4e9p-23, -0x1.e03eb4cee755cp-25,
      0x1.263bc8a1901ep-26}}, // 68/16
    {{{-0x1.64d969b4be4c4p-55, 0x1.fffffff6d1e56p-1},
      {0x1.76fc20fc4c506p-81, 0x1.44d26de513197p-27},
      {-0x1.888fa720048d5p-80, -0x1.5e32de7af8977p-25},
      {0x1.7532141480179p-78, 0x1.e9e05b3c8f38ap-24}},
     {-0x1.f2f6fa7db5b1dp-23, 0x1.899dcace485ebp-22, -0x1.f34b7eef3c9b1p-22,
      0x1.04be030272d14p-21, -0x1.c73bd2257171ep-22, 0x1.4edda838439f6p-22,
      -0x1.9fc860b474229p-23, 0x1.b0d686a25ff7cp-24, -0x1.72370fa7af349p-25,
      0x1.ee29f0d495ed7p-27}}, // 69/16
    {{{-0x1.4dbe49bec3ef2p-57, 0x1.fffffffabd229p-1},
      {-0x1.b6101ddd90bdbp-82, 0x1.7974e743dea3dp-28},
      {-0x1.00de5f55a9b08p-80, -0x1.9cd7dcf23b832p-26},
      {0x1.78be866df5fabp-81, 0x1.252af6f48c16ep-24}},
     {-0x1.2f7354e6b6be4p-23, 0x1.e7102f88aac97p-23, -0x1.3ab0b0f09fe65p-22,
      0x1.4f6108472d72ap-22, -0x1.2b631fb5b771bp-22, 0x1.c3b77353e13ecp-23,
      -0x1.20cda17595a48p-23, 0x1.37a00bff086c9p-24, -0x1.176bceabb09f7p-25,
      0x1.90b5e3cf554d1p-27}}, // 70/16
    {{{-0x1.35e8e39884f62p-56, 0x1.fffffffd01f89p-1},
      {0x1.32178ed1a6c0dp-83, 0x1.b334fac4b9f99p-29},
      {-0x1.0e4889c253f78p-83, -0x1.e2cec6323e50ep-27},
      {-0x1.fc46fb59bfcbbp-81, 0x1.5c027d5bba36ap-25}},
     {-0x1.6df4d024fffbep-24, 0x1.2aaf7c205b9eap-23, -0x1.8902edfbfefd6p-23,
      0x1.ab2ab1b338249p-23, -0x1.85abe0ff1ba49p-23, 0x1.2d32f7c3621ecp-23,
      -0x1.8c141c67361ccp-24, 0x1.b9fa6fbb9a95ap-25, -0x1.9db63fb19c969p-26,
      0x1.3b8e07870a16bp-27}}, // 71/16
    {{{0x1.d166bcb681c7bp-57, 0x1.fffffffe4fa3p-1},
      {-0x1.7303536c50b37p-84, 0x1.f1e3523b41d7dp-30},
      {-0x1.bd38844c4a6c5p-83, -0x1.180fde4155096p-27},
      {0x1.dd5fdc0865d8bp-81, 0x1.99b8665618d99p-26}},
     {-0x1.b598cb4614debp-25, 0x1.6b1baf456a84ep-24, -0x1.e650e3452e1p-24,
      0x1.0d678f85bb98fp-23, -0x1.f5f31b5e1314cp-24, 0x1.8d2e638d9f75bp-24,
      -0x1.0c3a43aa7835ep-24, 0x1.34ee6a127de73p-25, -0x1.2cd5b428c9554p-26,
      0x1.e48b0513e1226p-28}}, // 72/16
    {{{0x1.0df73e7d2fc98p-55, 0x1.ffffffff0dd2bp-1},
      {0x1.fbf537b47ce6dp-84, 0x1.1a94ff571654fp-30},
      {0x1.4c9c4c762188cp-82, -0x1.4251f33f5578fp-28},
      {0x1.94afae89f2eefp-87, 0x1.de6bc1f75bb9bp-27}},
     {-0x1.036b5fd1c4158p-25, 0x1.b58f1385def96p-25, -0x1.2a2347efb2135p-24,
      0x1.508db866ffep-24, -0x1.3ffea93467fbfp-24, 0x1.02ff87b2e2577p-24,
      -0x1.66e54eb04652dp-25, 0x1.a9ea2195c4985p-26, -0x1.ae3b864bd9186p-27,
      0x1.6bb883d7a2b06p-28}}, // 73/16
    {{{0x1.5fbc52d650a89p-55, 0x1.ffffffff79626p-1},
      {0x1.1a5c00d13a5f2p-85, 0x1.3e44e45301b92p-31},
      {-0x1.0cf4c1e3d6fbfp-84, -0x1.6fffa7fff9fe1p-29},
      {0x1.438e2ac19348fp-82, 0x1.1508f768eb555p-27}},
     {-0x1.30fd0c66a5b01p-26, 0x1.05563283e1361p-25, -0x1.6a3a9d4a6da46p-25,
      0x1.a06fc9ea921ebp-25, -0x1.93e268e746071p-25, 0x1.4e212f38f9c87p-25,
      -0x1.da89559e491c6p-26, 0x1.21b0c557b18cfp-26, -0x1.2ecea9af78a8fp-27,
      0x1.0b80bd3b1ce29p-28}}, // 74/16
    {{{-0x1.729d6819c7f34p-56, 0x1.ffffffffb5be5p-1},
      {-0x1.c45991834a34fp-88, 0x1.63ac6b4edc88ep-32},
      {-0x1.1b79c25e89428p-84, -0x1.a0ce0dc06a706p-30},
      {-0x1.8ad868b975b67p-82, 0x1.3e380dd7593a5p-28}},
     {-0x1.638bc4fb02cbap-27, 0x1.35753ad4c5875p-26, -0x1.b41f33cafccc9p-26,
      0x1.fe694e371a659p-26, -0x1.f8af0121a5e7cp-26, 0x1.aa77274dab3dbp-26,
      -0x1.3616fe99f19f3p-26, 0x1.84fddf4c674dcp-27, -0x1.a3ddc50633d2cp-28,
      0x1.822529b189e83p-29}}, // 75/16
    {{{0x1.f7bee7eb2342p-55, 0x1.ffffffffd759dp-1},
      {0x1.9d509f787b50ep-88, 0x1.8a61745ec7d1dp-33},
      {0x1.4a98215076c8p-85, -0x1.d453ba308d493p-31},
      {0x1.6bf2c7ee16b1bp-84, 0x1.6a8aeba4765aep-29}},
     {-0x1.9b017abbf1539p-28, 0x1.6b43c95302c89p-27, -0x1.042f2a66410c6p-26,
      0x1.35dc831945a9bp-26, -0x1.3834e4e13dedcp-26, 0x1.0d4cf48c6599fp-26,
      -0x1.90aa132c72227p-27, 0x1.01e4c086668e5p-27, -0x1.1eeb043bb237dp-28,
      0x1.11dd029bd7bfbp-29}}, // 76/16
    {{{-0x1.ea527e0bef1ecp-58, 0x1.ffffffffe9ebp-1},
      {0x1.dc96583bc1d87p-90, 0x1.b1e5acf351d87p-34},
      {-0x1.1fac9c44fca71p-85, -0x1.05042a0a5f3c3p-31},
      {-0x1.bf57c6389f6dp-85, 0x1.99ac8fd63c66cp-30}},
     {-0x1.d72344378e114p-29, 0x1.a6be9a123435bp-28, -0x1.33aacb4bf6ce3p-27,
      0x1.74b732e7ceaa7p-27, -0x1.7e7eab6578e6ap-27, 0x1.50959f2daae3bp-27,
      -0x1.ffed4b859bd78p-28, 0x1.51c7f99f8fda3p-28, -0x1.82ba5720b044p-29,
      0x1.7e1c8e75930a7p-30}}, // 77/16
    {{{0x1.7a2cb3d056eacp-55, 0x1.fffffffff4188p-1},
      {-0x1.fbec4689ff1dap-94, 0x1.d9a880f306bd8p-35},
      {0x1.89ac1fd7e0bbbp-86, -0x1.20a2ae94181b8p-32},
      {-0x1.fd8c3176d8c49p-87, 0x1.cb2a2e5641b36p-31}},
     {-0x1.0bc6ecf6645d8p-29, 0x1.e7ba5766cb95ap-29, -0x1.6893476b33c38p-28,
      0x1.bc2ac3bce3ac4p-28, -0x1.d00ffcf73cab7p-28, 0x1.a05e56a71c912p-28,
      -0x1.43759506a0001p-28, 0x1.b5239a5e5cc2bp-29, -0x1.012853a8b8f19p-29,
      0x1.0670ceaaac7bap-30}}, // 78/16
    {{{-0x1.6a87270d2450ep-57, 0x1.fffffffff9a1bp-1},
      {-0x1.8ad61debea5dfp-90, 0x1.0084ff125639dp-35},
      {0x1.c3b026779aa5fp-87, -0x1.3ca42adaa26f6p-33},
      {0x1.20d28bfabbb0dp-86, 0x1.fe73513c67bf8p-32}},
     {-0x1.2dd9aa5a2bee4p-30, 0x1.16ef6b93944a8p-29, -0x1.a2d58e9b2278bp-29,
      0x1.06389b9748f25p-28, -0x1.16cdd9ebd5c76p-28, 0x1.fdd861b55c502p-29,
      -0x1.945781eff3c56p-29, 0x1.178f3905f3e13p-29, -0x1.519498e66ae8cp-30,
      0x1.6329939c5734ap-31}}, // 79/16
    {{{-0x1.a759f7738935fp-56, 0x1.fffffffffc9e8p-1},
      {-0x1.0532e647cd418p-90, 0x1.13af4f04f9998p-36},
      {0x1.467f9fd9c091ep-88, -0x1.589b22c637ffep-34},
      {-0x1.b54ea0694c32dp-86, 0x1.196da0aa69776p-32}},
     {-0x1.516d3cb76c2a8p-31, 0x1.3c51d0aaa4419p-30, -0x1.e23586e1d0236p-30,
      0x1.32c72906e2a3cp-29, -0x1.4bcea4d4fbdb3p-29, 0x1.3505fd6432e1ep-29,
      -0x1.f41226936ced5p-30, 0x1.617998494db7cp-30, -0x1.b5969cc99e94fp-31,
      0x1.d9d11175dbd2ep-32}}, // 80/16
    {{{0x1.7ce07114e4fep-55, 0x1.fffffffffe38p-1},
      {-0x1.174c43a738d83p-91, 0x1.25f9ee0b923dcp-37},
      {-0x1.7a0de9817039bp-91, -0x1.74105146a5162p-35},
      {-0x1.2a3449566cf4p-88, 0x1.33cde4f35d941p-33}},
     {-0x1.760fe7b666392p-32, 0x1.63a70fd66d485p-31, -0x1.1324f6fb6decfp-30,
      0x1.63a31a36b815cp-30, -0x1.8724ca89a96d5p-30, 0x1.72e290891e5dep-30,
      -0x1.31fc02f5342e7p-30, 0x1.b9e8b0e7fa322p-31, -0x1.18235c2036ed3p-31,
      0x1.37ba5f3f8525p-32}}, // 81/16
    {{{-0x1.3eafccbc6e8b7p-56, 0x1.ffffffffff11ap-1},
      {-0x1.1cdf083ee84bcp-92, 0x1.370ab8327af5ep-38},
      {-0x1.4c08f5bd997bep-92, -0x1.8e85bc00ad8bp-36},
      {-0x1.bba836b4676ffp-89, 0x1.4decacbf8701ap-34}},
     {-0x1.9b3c55800869ap-33, 0x1.8c78e44811b28p-32, -0x1.373cd6e3f4f4ap-31,
      0x1.988ab1c536dd3p-31, -0x1.c8c018018c16fp-31, 0x1.b8bfce1b6a364p-31,
      -0x1.729162312895bp-31, 0x1.112de726fe54p-31, -0x1.626354e33b833p-32,
      0x1.94bdd23ca3b67p-33}}, // 82/16
    {{{0x1.b0edc5a89ab8fp-56, 0x1.ffffffffff845p-1},
      {0x1.a74852413b364p-93, 0x1.46897d4b69fc6p-39},
      {-0x1.44f1caac98ca5p-91, -0x1.a77a4e7dcd735p-37},
      {-0x1.29ae53e113bc3p-92, 0x1.67543695dcc12p-35}},
     {-0x1.c05c1e2fc7105p-34, 0x1.b639419fedf8ep-33, -0x1.5cfd7eb9c1025p-32,
      0x1.d11578959ba45p-32, -0x1.082f9e9d1bf57p-31, 0x1.0354ceadad8afp-31,
      -0x1.bc2dfa2690a64p-32, 0x1.4e11efdc68123p-32, -0x1.bb101d235f656p-33,
      0x1.035f988644ef1p-33}}, // 83/16
    {{{0x1.07ba96a6b2e1ap-55, 0x1.ffffffffffc05p-1},
      {0x1.ff6225885735p-96, 0x1.5422ef5d8949dp-40},
      {-0x1.cf9868a1793acp-93, -0x1.be6dda2ac430ep-38},
      {-0x1.4503aa2c217fdp-91, 0x1.7f8a0f3e23794p-36}},
     {-0x1.e4cb4aea710d1p-35, 0x1.e044b3eb1a717p-34, -0x1.83ea4ba25a448p-33,
      0x1.065958aed15d7p-32, -0x1.2ec54e940db0fp-32, 0x1.2e385fc3a026fp-32,
      -0x1.07815c45933cap-32, 0x1.9425acbdd20eap-33, -0x1.11c7574f11f87p-33,
      0x1.484483b3371dap-34}}, // 84/16
    {{{-0x1.dcf8b10ff973bp-55, 0x1.ffffffffffdf8p-1},
      {0x1.65b26542e9e5ap-98, 0x1.5f8b87a31bd85p-41},
      {0x1.349de230642b6p-93, -0x1.d2e55024a0fb5p-39},
      {-0x1.c784ec89054dp-91, 0x1.9612cc225df4bp-37}},
     {-0x1.03ee5f38b9b49p-35, 0x1.04f2f71e2e96bp-34, -0x1.ab7099f99e01bp-34,
      0x1.2554b8f609fd1p-33, -0x1.57c8752774563p-33, 0x1.5cd182c967665p-33,
      -0x1.3580a8444f948p-33, 0x1.e3be72b1c25ep-34, -0x1.4e86bace0629ap-34,
      0x1.9a61979181336p-35}}, // 85/16
    {{{0x1.14be6226402c7p-56, 0x1.ffffffffffef8p-1},
      {0x1.24038ae49efbdp-98, 0x1.68823e52970bep-42},
      {-0x1.a21930a8cd689p-94, -0x1.e46f03befaf7fp-40},
      {-0x1.f5a41e774e265p-92, 0x1.aa76120eb3034p-38}},
     {-0x1.146faeb89061p-36, 0x1.192d3b25dae4fp-35, -0x1.d2eaae6914ef6p-35,
      0x1.450d4b1246c74p-34, -0x1.82c3010c284b4p-34, 0x1.8ec2c7fcbecf9p-34,
      -0x1.67e90893f09ffp-34, 0x1.1e7a8e0ec8711p-34, -0x1.9435ee5852925p-35,
      0x1.fae61c832b2efp-36}}, // 86/16
    {{{0x1.00fa07f7fb612p-55, 0x1.fffffffffff7bp-1},
      {0x1.2bc1802866176p-98, 0x1.6ed2f2515e933p-43},
      {0x1.e4427ae48a9c2p-95, -0x1.f2a6c1669c902p-41},
      {0x1.4604674b21525p-93, 0x1.bc42ba38a13f8p-39}},
     {-0x1.2391e135afab8p-37, 0x1.2c6c24550f64fp-36, -0x1.f9a3c1b0e1479p-36,
      0x1.6502546ab341ap-35, -0x1.af22316e181c7p-35, 0x1.c388dd1764f21p-35,
      -0x1.9e65df1db0f56p-35, 0x1.4fcd27877d44p-35, -0x1.e3109bcb1f5cp-36,
      0x1.35639e900335bp-36}}, // 87/16
    {{{-0x1.182b326b228dcp-55, 0x1.fffffffffffbep-1},
      {-0x1.60bc7761ca394p-101, 0x1.7258610b3b233p-44},
      {-0x1.0d7e6decc4f8ap-98, -0x1.fd39856f71506p-42},
      {0x1.52b043010754fp-95, 0x1.cb12e2f5ebf8fp-40}},
     {-0x1.31011e96bfdedp-38, 0x1.3e4a1f8967022p-37, -0x1.0f6e89cd8091p-36,
      0x1.84a4e0fbb7accp-36, -0x1.dc38bc64eeb79p-36, 0x1.fa7a9e1187297p-36,
      -0x1.d8771a9aefedbp-36, 0x1.85963d3fa1f4ep-36, -0x1.1d8920b8301b7p-36,
      0x1.7554a960d4f69p-37}}, // 88/16
    {{{0x1.5669e670f914bp-56, 0x1.fffffffffffdfp-1},
      {0x1.1c553d0f2268ep-100, 0x1.72fd93e036cdcp-45},
      {-0x1.0b6688e90bd9ep-98, -0x1.01f450d1e61b1p-42},
      {0x1.c7ea769ef3bf2p-98, 0x1.d68fb81b2ed89p-41}},
     {-0x1.3c706aa4d2517p-39, 0x1.4e6479565838ep-38, -0x1.20e9eb8375e6dp-37,
      0x1.a35b9d2fcac8p-37, -0x1.04a1357d2538ap-36, 0x1.196579f27dd9bp-36,
      -0x1.0ab824e9a83c6p-36, 0x1.bf68355f5f78ap-37, -0x1.4df5a83c09a69p-37,
      0x1.bd649917580d1p-38}}, // 89/16
    {{{-0x1.20ef3618f2d54p-56, 0x1.ffffffffffffp-1},
      {-0x1.b0d0718f5cfd3p-103, 0x1.70beaf9c7ffb6p-46},
      {0x1.182947ec66b1p-99, -0x1.0346137a09fccp-43},
      {-0x1.5e2090571793fp-98, 0x1.de74c0dc3abap-42}},
     {-0x1.459c8175c38afp-40, 0x1.5c5ee402a02eep-39, -0x1.30e3dc0ff1ab4p-38,
      0x1.c0877a56439cep-38, -0x1.1ab48f02f237fp-37, 0x1.35c64dfb4bc16p-37,
      -0x1.2a3cdc2bf640ap-37, 0x1.fca6a42cea8acp-38, -0x1.827c3541a2b74p-38,
      0x1.06b9bb0970a89p-38}}, // 90/16
    {{{0x1.0160ef15c497dp-56, 0x1.ffffffffffff8p-1},
      {-0x1.f81d6faa99c8dp-101, 0x1.6ba91ac734786p-47},
      {0x1.5993b58d25532p-100, -0x1.028a39099f4d9p-44},
      {-0x1.b292ca1c04f92p-98, 0x1.e292863e1795ep-43}},
     {-0x1.4c4e690fbe215p-41, 0x1.67e6e5ac60fd1p-40, -0x1.3f00d80a59edbp-39,
      0x1.db88ee63eb28bp-39, -0x1.2fe58b79ed432p-38, 0x1.51dbeae22a581p-38,
      -0x1.4a49e1ac4c62ep-38, 0x1.1e432d67585a3p-38, -0x1.ba9e4d5413bf6p-39,
      0x1.328ce67229971p-39}}, // 91/16
    {{{0x1.8115fd1b12786p-56, 0x1.ffffffffffffcp-1},
      {0x1.f38800a69fe98p-105, 0x1.63daf8b4b1e0cp-48},
      {-0x1.59c2701df0bbfp-100, -0x1.ff8ac583bfb31p-46},
      {-0x1.35f2af39130bdp-98, 0x1.e2d06d6fd401ap-44}},
     {-0x1.505d9535a1b81p-42, 0x1.70b70116486d4p-41, -0x1.4aed68293ee4fp-40,
      0x1.f3c5929c895efp-40, -0x1.43c123ee60917p-39, 0x1.6d18ea5326edp-39,
      -0x1.6a4e3a492865bp-39, 0x1.3f07e3641ce1cp-39, -0x1.f5afa7fd1b99ap-40,
      0x1.61d0f54a3aefap-40}}, // 92/16
    {{{0x1.59ab24e589a3p-56, 0x1.ffffffffffffep-1},
      {-0x1.1cf9bdada0bfep-103, 0x1.5982008db1304p-49},
      {-0x1.a1e5185fb2693p-101, -0x1.f610e8cde57a1p-47},
      {-0x1.7f26e37d6930cp-102, 0x1.df2dac2f2d47fp-45}},
     {-0x1.51b17f95fcc91p-43, 0x1.76996ddc975d7p-42, -0x1.546155a7f71dap-41,
      0x1.0456ed89c4f25p-40, -0x1.55d62c910e918p-40, 0x1.86ead99977305p-40,
      -0x1.89aba61a64c46p-40, 0x1.6011e175fb0fcp-40, -0x1.196bad9c990ap-40,
      0x1.9402195e2d5a9p-41}}, // 93/16
    {{{0x1.0439397b5f70ap-56, 0x1.fffffffffffffp-1},
      {0x1.533947579e54dp-104, 0x1.4cd9c04158cd7p-50},
      {-0x1.123c20c8b08c9p-102, -0x1.e8dfd25ffa6dcp-48},
      {0x1.8ae8b290087a7p-101, 0x1.d7c149fc9e073p-46}},
     {-0x1.50429df3842bp-44, 0x1.796a3a04a8924p-43, -0x1.5b22817aba1d7p-42,
      0x1.0ce14dc9c5faap-41, -0x1.65b980f3348e2p-41, 0x1.9ebf43e481ac6p-41,
      -0x1.a7bb7dd3bf60fp-41, 0x1.80c169d78e7bp-41, -0x1.3889b41660747p-41,
      0x1.c8739a8fc1403p-42}}, // 94/16
    {{{-0x1.a6d7d18831888p-55, 0x1p+0},
      {0x1.68cf6480a3817p-105, 0x1.3e296303b2297p-51},
      {0x1.586c26d10d4bep-103, -0x1.d8456ef97c759p-49},
      {-0x1.a704add6e33b1p-101, 0x1.ccb92e6c24c8dp-47}},
     {-0x1.4c1aa8cf10b54p-45, 0x1.7918b6b83c0fbp-44, -0x1.5f07365cc71f3p-43,
      0x1.134d070b5921ep-42, -0x1.730a22eae78bp-42, 0x1.b4091041f5829p-42,
      -0x1.c3d456b2c9ab3p-42, 0x1.a06b4f4c53482p-42, -0x1.579f5a4e42676p-42,
      0x1.fe51fc906babdp-43}}, // 95/16
    {{{-0x1.8cf81557d20b6p-56, 0x1p+0},
      {-0x1.1566d13fe4564p-106, 0x1.2dc119095729fp-52},
      {-0x1.7f971880a5fa6p-106, -0x1.c4a1a58e02beep-50},
      {0x1.ec0a549b4e56ep-104, 0x1.be584a5dd0eep-48}},
     {-0x1.45542efe11f93p-46, 0x1.75a81c0090eefp-45, -0x1.5ff7d49a4b77ep-44,
      0x1.177209e5be27dp-43, -0x1.7d75137ef0936p-43, 0x1.c645ed673f594p-43,
      -0x1.dd502a7c15df2p-43, 0x1.be5ea11961469p-43, -0x1.760caa2d5df63p-43,
      0x1.1a53adc08df04p-43}}, // 96/16
};

// 2 / sqrt(pi) * (-1)^k / (k! * (2k + 1))
LIBC_INLINE_VAR constexpr DoubleDouble ERF_SMALL[3] = {
    {0x1.1ae3a914fed8p-56, 0x1.20dd750429b6dp+0},
    {0x1.ee12e49cab7p-57, -0x1.812746b0379e7p-2},
    {-0x1.2871bc5e00766p-58, 0x1.ce2f21a042be2p-4},
};

#ifndef LIBC_MATH_HAS_SKIP_ACCURATE_PASS
// For 0 < x < 7:
//   erf(x) = 2 / sqrt(pi) * e^(-x^2) * x * (1 + 2x^2 / 3 + (2x^2)^2 / (3 * 5) +
//            + (2x^2)^3 / (3 * 5 * 7) + ...).
// All terms are positive, and less than 400 are needed. The relative error is
// less than 400 * 2^-251 < 2^-242.
LIBC_INLINE DFloat256 erf_f256(double x) {
  // round(2 / sqrt(pi), 256, RN)
  constexpr DFloat256 TWO_OVER_SQRT_PI(
      Sign::POS, -255,
      0x906eba82'14db688d'71d48a7f'6bfec344'1409a0eb'ac3e7517'39a15830'cce620b1_u256);
  const DFloat256 xf(x);
  DFloat256 y = fputil::quick_mul(xf, xf);
  DFloat256 e = y;
  e.sign = Sign::NEG;
  e = dfloat256_internal::exp_f256(e);
  y.exponent += 1;
  DFloat256 term(1.0);
  DFloat256 sum = term;
  // The terms grow as long as 2x^2 > d, and after that they get smaller.
  for (uint16_t d = 3; term.exponent > sum.exponent - 256 || d < 2 * x * x;
       d = static_cast<uint16_t>(d + 2)) {
    term = dfloat256_internal::div_small(fputil::quick_mul(term, y), d);
    sum = fputil::quick_add(sum, term);
  }
  return fputil::quick_mul(fputil::quick_mul(sum, e),
                           fputil::quick_mul(xf, TWO_OVER_SQRT_PI));
}
#endif // !LIBC_MATH_HAS_SKIP_ACCURATE_PASS

} // namespace erf_internal

// Correctly rounded in all rounding modes: one pass with an error of less than
// 2^-68, and if that is not enough to round, one with 256 bits. erf(x) is not a
// double or between two but for x = 0, and that it is nearer to such a point
// than 2^-130 is not to be expected in the 2^64 inputs.
LIBC_INLINE double erf(double x) {
  using namespace erf_internal;
  using FPBits = fputil::FPBits<double>;
  const FPBits xbits(x);
  const double x_abs = xbits.abs().get_val();

  // |x| > 6, or NaN. As integers: a comparison with a quiet NaN raises
  // FE_INVALID.
  if (LIBC_UNLIKELY(xbits.abs().uintval() > FPBits(6.0).uintval())) {
    if (xbits.is_signaling_nan()) {
      fputil::raise_except_if_required(FE_INVALID);
      return FPBits::quiet_nan().get_val();
    }
    if (xbits.is_nan())
      return x;
    const double one = FPBits::one(xbits.sign()).get_val();
    if (xbits.is_inf())
      return one;
    // 1 - erf(6) < 2^-55
    return xbits.is_neg() ? fputil::round_result_slightly_up(one)
                          : fputil::round_result_slightly_down(one);
  }
  if (LIBC_UNLIKELY(xbits.is_zero()))
    return x;

  DoubleDouble r;
  double err;
  if (x_abs < 0x1.8p-4) {
    // The lower part of the first pass may underflow.
    if (LIBC_UNLIKELY(x_abs < 0x1.0p-700)) {
#ifdef LIBC_MATH_HAS_SKIP_ACCURATE_PASS
      return x * ERF_SMALL[0].hi;
#else
      DFloat256 w = erf_f256(x_abs);
      w.sign = xbits.sign();
      return w.template as<double, /*ShouldSignalExceptions=*/true>();
#endif // LIBC_MATH_HAS_SKIP_ACCURATE_PASS
    }
    // x * 2 / sqrt(pi) * (1 - x^2 / 3 + x^4 / 10 - ...)
    const DoubleDouble y = fputil::exact_mult(x_abs, x_abs);
    const double q = fputil::polyeval(
        y.hi, -0x1.b82ce31288b51p-6, 0x1.565bcd0e6a53fp-8,
        -0x1.c02db40040b86p-11, 0x1.f9a326f9b89b7p-14, -0x1.f4d25c3e0c2ebp-17,
        0x1.b9e6c9dc651a3p-20, -0x1.5f742ec43e71ap-23);
    DoubleDouble p = fputil::add(ERF_SMALL[2], y.hi * q);
    p = fputil::multiply_add(y, p, ERF_SMALL[1]);
    p = fputil::multiply_add(y, p, ERF_SMALL[0]);
    r = fputil::quick_mult(x_abs, p);
    err = r.hi * 0x1.0p-70;
  } else {
    const int i = static_cast<int>(fputil::multiply_add(x_abs, 16.0, 0.5));
    const ErfPiece &c = ERF_PIECES[i - 1];
    // Exact
    const double h =
        fputil::multiply_add(static_cast<double>(i), -0.0625, x_abs);
    const double q = fputil::polyeval(h, c.b[0], c.b[1], c.b[2], c.b[3], c.b[4],
                                      c.b[5], c.b[6], c.b[7], c.b[8], c.b[9]);
    DoubleDouble p = fputil::add(c.a[3], h * q);
    p = fputil::add(c.a[2], fputil::quick_mult(h, p));
    p = fputil::add(c.a[1], fputil::quick_mult(h, p));
    r = fputil::add(c.a[0], fputil::quick_mult(h, p));
    err = 0x1.0p-68;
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

  // 256-bit precision. This happens for about 1 of 2^14 inputs.
  DFloat256 w = erf_f256(x_abs);
  w.sign = xbits.sign();
  return static_cast<double>(w);
#endif // LIBC_MATH_HAS_SKIP_ACCURATE_PASS
}

} // namespace math

} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_MATH_ERF_H
