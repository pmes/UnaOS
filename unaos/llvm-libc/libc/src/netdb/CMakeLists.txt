if(EXISTS ${CMAKE_CURRENT_SOURCE_DIR}/${LIBC_TARGET_OS})
  add_subdirectory(${CMAKE_CURRENT_SOURCE_DIR}/${LIBC_TARGET_OS})
endif()

add_header_library(
  services
  HDRS
    services.h
  DEPENDS
    libc.src.__support.CPP.string_view
    libc.src.__support.common
    libc.src.__support.macros.config
)

add_entrypoint_object(
  freeaddrinfo
  SRCS
    freeaddrinfo.cpp
  HDRS
    freeaddrinfo.h
  DEPENDS
    libc.hdr.func.free
    libc.hdr.types.struct_addrinfo
    libc.src.__support.common
    libc.src.__support.macros.config
)

add_entrypoint_object(
  gai_strerror
  SRCS
    gai_strerror.cpp
  HDRS
    gai_strerror.h
  DEPENDS
    libc.hdr.netdb_macros
    libc.src.__support.common
    libc.src.__support.macros.config
)

add_entrypoint_object(
  getaddrinfo
  ALIAS
  DEPENDS
    .${LIBC_TARGET_OS}.getaddrinfo
)

add_entrypoint_object(
  getnameinfo
  ALIAS
  DEPENDS
    .${LIBC_TARGET_OS}.getnameinfo
)
