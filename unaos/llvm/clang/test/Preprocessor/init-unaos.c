// RUN: %clang_cc1 -triple x86_64-unknown-unaos -E -dM < /dev/null \
// RUN:   | FileCheck -match-full-lines -check-prefix UNAOS %s
// RUN: %clang_cc1 -triple aarch64-unknown-unaos -E -dM < /dev/null \
// RUN:   | FileCheck -match-full-lines -check-prefix UNAOS %s
// UNAOS-DAG: #define __ELF__ 1
// UNAOS-DAG: #define __LP64__ 1
// UNAOS-DAG: #define __WINT_TYPE__ unsigned int
// UNAOS-DAG: #define __unaos__ 1

// RUN: %clang_cc1 -triple x86_64-unknown-unaos -E -dM < /dev/null \
// RUN:   | FileCheck -implicit-check-not=_REENTRANT \
// RUN:     -implicit-check-not=__unix__ -check-prefix NO-THREADS %s
// NO-THREADS: #define __unaos__ 1

// RUN: %clang_cc1 -triple x86_64-unknown-unaos -pthread -E -dM < /dev/null \
// RUN:   | FileCheck -match-full-lines -check-prefix THREADS %s
// THREADS: #define _REENTRANT 1
