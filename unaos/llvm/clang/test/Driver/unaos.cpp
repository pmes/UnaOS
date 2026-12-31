// UNSUPPORTED: system-windows

/// Check default header and linker arguments for each supported triple.
// RUN: %clang -### %s --target=x86_64-unknown-unaos \
// RUN:   --sysroot=%S/Inputs/unaos_tree \
// RUN:   -resource-dir=%S/Inputs/resource_dir_with_per_target_subdir \
// RUN:   2>&1 | FileCheck %s --check-prefix=DEFAULT

// RUN: %clang -### %s --target=aarch64-unknown-unaos \
// RUN:   --sysroot=%S/Inputs/unaos_tree \
// RUN:   -resource-dir=%S/Inputs/resource_dir_with_per_target_subdir \
// RUN:   2>&1 | FileCheck %s --check-prefix=DEFAULT

// DEFAULT:      "-cc1" "-triple" "[[TRIPLE:(x86_64|aarch64)-unknown-unaos]]"
// DEFAULT-SAME: "-mrelocation-model" "pic" "-pic-level" "2" "-pic-is-pie"
// DEFAULT-SAME: "-funwind-tables=2"
// DEFAULT-SAME: "-resource-dir" "[[RESOURCE:[^"]+]]"
// DEFAULT-SAME: "-isysroot" "[[SYSROOT:[^"]+]]"
// DEFAULT-SAME: "-internal-isystem" "[[RESOURCE]]/include"
// DEFAULT-SAME: "-internal-externc-isystem" "[[SYSROOT]]/include"
// DEFAULT:      ld.lld"
// DEFAULT-SAME: "--sysroot=[[SYSROOT]]"
// DEFAULT-SAME: "-static" "-pie" "--no-dynamic-linker" "-z" "text"
// DEFAULT-NOT:  "--image-base
// DEFAULT-SAME: "-z" "max-page-size=0x1000" "-z" "stack-size=0x100000"
// DEFAULT-SAME: "--eh-frame-hdr"
// DEFAULT-SAME: "-o" "a.out"
// DEFAULT-SAME: "[[SYSROOT]]/lib/crt1.o"
// DEFAULT-SAME: "-L[[SYSROOT]]/lib"
// DEFAULT-SAME: "[[RESOURCE]]/lib/[[TRIPLE]]/libclang_rt.builtins.a"
// DEFAULT-SAME: "-lunwind"
// DEFAULT-SAME: "-lc"

/// There is no dynamic linker.
// DEFAULT-NOT:  "-dynamic-linker"

/// Check the C++ libraries.
// RUN: %clangxx -### %s --target=x86_64-unknown-unaos \
// RUN:   --sysroot=%S/Inputs/unaos_tree \
// RUN:   -resource-dir=%S/Inputs/resource_dir_with_per_target_subdir \
// RUN:   2>&1 | FileCheck %s --check-prefix=CXX
// CXX:      ld.lld"
// CXX-SAME: "-lc++" "-lm"
// CXX-SAME: libclang_rt.builtins.a"
// CXX-SAME: "-lunwind"
// CXX-SAME: "-lc"

/// Check include paths with -nostdinc, -nobuiltininc and -nostdlibinc.
// RUN: %clang -### %s --target=x86_64-unknown-unaos \
// RUN:   --sysroot=%S/Inputs/unaos_tree -resource-dir=%S/Inputs/resource_dir \
// RUN:   -fsyntax-only -nostdinc 2>&1 | FileCheck %s --check-prefix=NOSTDINC
// NOSTDINC:     "-nostdsysteminc" "-nobuiltininc"
// NOSTDINC-NOT: /include

// RUN: %clang -### %s --target=x86_64-unknown-unaos \
// RUN:   --sysroot=%S/Inputs/unaos_tree -resource-dir=%S/Inputs/resource_dir \
// RUN:   -fsyntax-only -nobuiltininc 2>&1 \
// RUN:   | FileCheck %s --check-prefix=NOBUILTININC
// NOBUILTININC:      "-resource-dir" "[[RESOURCE:[^"]+]]"
// NOBUILTININC-NOT:  "-internal-isystem" "[[RESOURCE]]/include"
// NOBUILTININC-SAME: "-internal-externc-isystem" "{{[^"]+}}/unaos_tree/include"

// RUN: %clang -### %s --target=x86_64-unknown-unaos \
// RUN:   --sysroot=%S/Inputs/unaos_tree -resource-dir=%S/Inputs/resource_dir \
// RUN:   -fsyntax-only -nostdlibinc 2>&1 \
// RUN:   | FileCheck %s --check-prefix=NOSTDLIBINC
// NOSTDLIBINC:      "-resource-dir" "[[RESOURCE:[^"]+]]"
// NOSTDLIBINC-SAME: "-internal-isystem" "[[RESOURCE]]/include"
// NOSTDLIBINC-NOT:  "{{[^"]+}}/unaos_tree/include"

/// The x86_64 ABI has no red zone, but one can be asked for.
// RUN: %clang -### -c %s --target=x86_64-unknown-unaos 2>&1 \
// RUN:   | FileCheck %s --check-prefix=NO-REDZONE
// NO-REDZONE: "-disable-red-zone"
// RUN: %clang -### -c %s --target=x86_64-unknown-unaos -mred-zone 2>&1 \
// RUN:   | FileCheck %s --check-prefix=REDZONE
// REDZONE-NOT: "-disable-red-zone"

/// A direct call does not reach the address 0 of an undefined weak function.
// RUN: %clang -### -c %s --target=x86_64-unknown-unaos 2>&1 \
// RUN:   | FileCheck %s --check-prefix=NO-PLT
// NO-PLT: "-fno-plt"
// RUN: %clang -### -c %s --target=x86_64-unknown-unaos -fplt 2>&1 \
// RUN:   | FileCheck %s --check-prefix=PLT
// PLT-NOT: "-fno-plt"

/// There is no dynamic linker.
// RUN: not %clang -### %s --target=x86_64-unknown-unaos -shared 2>&1 \
// RUN:   | FileCheck %s --check-prefix=SHARED
// SHARED: error: unsupported option '-shared' for target 'x86_64-unknown-unaos'
// RUN: not %clang -### %s --target=x86_64-unknown-unaos -pie 2>&1 \
// RUN:   | FileCheck %s --check-prefix=PIE
// PIE: error: unsupported option '-pie' for target 'x86_64-unknown-unaos'

/// The kernel relocates a static PIE: it has the same start code. Nothing needs
/// to ask for one, but it can.
// RUN: %clang -### %s --target=x86_64-unknown-unaos -static-pie \
// RUN:   --sysroot=%S/Inputs/unaos_tree 2>&1 \
// RUN:   | FileCheck %s --check-prefix=STATIC-PIE
// RUN: %clang -### %s --target=aarch64-unknown-unaos -static-pie \
// RUN:   --sysroot=%S/Inputs/unaos_tree 2>&1 \
// RUN:   | FileCheck %s --check-prefix=STATIC-PIE
// STATIC-PIE:      ld.lld"
// STATIC-PIE-SAME: "-static" "-pie" "--no-dynamic-linker" "-z" "text"
// STATIC-PIE-NOT:  "--image-base
// STATIC-PIE-SAME: "{{[^"]+}}/lib/crt1.o"

/// -no-pie asks for the fixed address.
// RUN: %clang -### %s --target=x86_64-unknown-unaos -no-pie \
// RUN:   --sysroot=%S/Inputs/unaos_tree 2>&1 \
// RUN:   | FileCheck %s --check-prefixes=NO-PIE,NO-PIE-X86_64
// RUN: %clang -### %s --target=aarch64-unknown-unaos -no-pie \
// RUN:   --sysroot=%S/Inputs/unaos_tree 2>&1 \
// RUN:   | FileCheck %s --check-prefixes=NO-PIE,NO-PIE-AARCH64
// NO-PIE:              ld.lld"
// NO-PIE-NOT:          "-pie"
// NO-PIE-X86_64-SAME:  "-static" "--image-base=0x10000200000"
// NO-PIE-AARCH64-SAME: "-static" "--image-base=0x7840200000"
// NO-PIE-SAME:         "{{[^"]+}}/lib/crt1.o"
// RUN: not %clang -### %s --target=x86_64-unknown-unaos -static-pie -no-pie \
// RUN:   2>&1 | FileCheck %s --check-prefix=MIX
// MIX: error: cannot specify '{{-?}}nopie' along with '{{-?}}static-pie'

/// Every program is static. -static changes nothing, so it is still a PIE.
// RUN: %clang -### %s --target=x86_64-unknown-unaos -static -pthread 2>&1 \
// RUN:   | FileCheck %s --check-prefix=STATIC
// STATIC-NOT: warning: argument unused
// STATIC:     "-static" "-pie"

/// -nostdlib, -nostartfiles, -nodefaultlibs, -nolibc and -r.
// RUN: %clang -### %s --target=x86_64-unknown-unaos -nostdlib 2>&1 \
// RUN:   | FileCheck %s --check-prefix=NOSTDLIB
// NOSTDLIB:     ld.lld"
// NOSTDLIB-NOT: crt1.o
// NOSTDLIB-NOT: "-l
// NOSTDLIB-NOT: libclang_rt.builtins

// RUN: %clang -### %s --target=x86_64-unknown-unaos -nostartfiles 2>&1 \
// RUN:   | FileCheck %s --check-prefix=NOSTARTFILES
// NOSTARTFILES:     ld.lld"
// NOSTARTFILES-NOT: crt1.o
// NOSTARTFILES:     "-lc"

// RUN: %clang -### %s --target=x86_64-unknown-unaos -nodefaultlibs 2>&1 \
// RUN:   | FileCheck %s --check-prefix=NODEFAULTLIBS
// NODEFAULTLIBS:     ld.lld"
// NODEFAULTLIBS:     crt1.o"
// NODEFAULTLIBS-NOT: "-l

// RUN: %clang -### %s --target=x86_64-unknown-unaos -nolibc 2>&1 \
// RUN:   | FileCheck %s --check-prefix=NOLIBC
// NOLIBC:     crt1.o"
// NOLIBC:     libclang_rt.builtins
// NOLIBC-NOT: "-lc"

// RUN: %clang -### %s --target=x86_64-unknown-unaos -r 2>&1 \
// RUN:   | FileCheck %s --check-prefix=RELOCATABLE
// RELOCATABLE:     ld.lld"
// RELOCATABLE-SAME: "-r"
// RELOCATABLE-NOT: "--image-base
// RELOCATABLE-NOT: crt1.o
// RELOCATABLE-NOT: "-l
