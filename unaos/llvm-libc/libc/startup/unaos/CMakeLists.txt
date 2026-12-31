add_object_library(
  crt1
  SRCS
    crt1.cpp
  DEPENDS
    libc.hdr.stdint_proxy
    libc.hdr.sys_mman_macros
    libc.hdr.types.size_t
    libc.include.sys_syscall
    libc.src.__support.OSUtil.osutil
    libc.src.__support.OSUtil.unaos.syscall_wrappers.getrandom
    libc.src.__support.OSUtil.unaos.syscall_wrappers.mmap
    libc.src.__support.OSUtil.unaos.syscall_wrappers.munmap
    libc.src.__support.macros.config
    libc.src.__support.threads.thread
    libc.src.__support.threads.unaos.tls
    libc.src.stdlib.atexit
    libc.src.stdlib.exit
    libc.src.unistd.environ
  COMPILE_OPTIONS
    -ffreestanding       # To avoid compiler warnings about calling the main function.
    -fno-builtin         # avoid emit unexpected calls
    -fno-stack-protector # stack protect canary is not available yet.
)
set_target_properties(
  libc.startup.unaos.crt1
  PROPERTIES
    OUTPUT_NAME crt1.o
)

add_custom_target(libc-startup)
add_dependencies(libc-startup libc.startup.unaos.crt1)
install(FILES $<TARGET_OBJECTS:libc.startup.unaos.crt1>
        DESTINATION ${LIBC_INSTALL_LIBRARY_DIR}
        RENAME $<TARGET_PROPERTY:libc.startup.unaos.crt1,OUTPUT_NAME>
        COMPONENT libc)
