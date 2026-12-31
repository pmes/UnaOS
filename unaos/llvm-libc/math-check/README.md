# Checks of the functions of `double` against MPFR

They run on the machine that builds, not on UnaOS. The unit tests in LLVM's own form are in `../libc/test/src/math`.

- `gen_erf.cpp` writes the numbers in `erf.h`, with MPFR at 1500 bits.
- `test.cpp` compares a function with the correctly rounded result in all four rounding modes.
- `acc.cpp` measures the error of each pass against MPFR with 400 bits.
- `mpfr_decl.h` declares what they use of MPFR 6.2, for a machine that has the library, which GCC needs, but not its header.

```
clang++ -std=c++17 -O2 -frounding-math -ffp-contract=off -DLIBC_NAMESPACE=__llvm_libc_t -DNDEBUG \
  -DLIBC_ERRNO_MODE=LIBC_ERRNO_MODE_SYSTEM_INLINE -I<laid llvm-project>/libc \
  '-DFNH="src/__support/math/sinh.h"' -DFUT=M::sinh -DMF=mpfr_sinh '-DNAME="sinh"' \
  test.cpp /usr/lib/x86_64-linux-gnu/libmpfr.so.6 -o t && ./t 1000000 1e-9 710
```

The numbers after the program are how many inputs, from, to. Half are uniform in the exponent and half in the value;
each is taken with a random sign, and in four rounding modes.
