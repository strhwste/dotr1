# CMake toolchain file: cross build of NeMo-Speech.cpp for the Rabbit R1.
#
# ASR_TOOLCHAIN_ROOT names the install root of an Arm GNU toolchain
# (aarch64-none-linux-gnu); see asr/README.md for where to get one and which
# release this was verified with. The R1's rootfs is a single static musl
# Rust binary with no dynamic loader, so everything here serves one end:
# fully static aarch64 executables that need nothing but the kernel.
#
# Usage:
#   cmake --preset cpu-asr -DCMAKE_TOOLCHAIN_FILE=<this file> ...
#
# With ASR_TOOLCHAIN_ROOT unset and the host already aarch64 Linux, build
# without this file (scripts/build-asr.sh does that); the system compiler is
# the target compiler there.
if(NOT DEFINED ENV{ASR_TOOLCHAIN_ROOT})
    message(FATAL_ERROR "set ASR_TOOLCHAIN_ROOT to the Arm GNU toolchain's install root (see asr/README.md)")
endif()
set(TOOLCHAIN_ROOT "$ENV{ASR_TOOLCHAIN_ROOT}")
set(TRIPLE aarch64-none-linux-gnu)
# The Windows host build of the toolchain carries .exe on every program; the
# Linux and macOS host builds do not.
if(WIN32)
    set(TRIPLE_EXE .exe)
else()
    set(TRIPLE_EXE "")
endif()

set(CMAKE_SYSTEM_NAME Linux)
set(CMAKE_SYSTEM_PROCESSOR aarch64)

set(CMAKE_C_COMPILER "${TOOLCHAIN_ROOT}/bin/${TRIPLE}-gcc${TRIPLE_EXE}")
set(CMAKE_CXX_COMPILER "${TOOLCHAIN_ROOT}/bin/${TRIPLE}-g++${TRIPLE_EXE}")
set(CMAKE_AR "${TOOLCHAIN_ROOT}/bin/${TRIPLE}-ar${TRIPLE_EXE}")
set(CMAKE_RANLIB "${TOOLCHAIN_ROOT}/bin/${TRIPLE}-ranlib${TRIPLE_EXE}")
set(CMAKE_STRIP "${TOOLCHAIN_ROOT}/bin/${TRIPLE}-strip${TRIPLE_EXE}")
set(CMAKE_OBJCOPY "${TOOLCHAIN_ROOT}/bin/${TRIPLE}-objcopy${TRIPLE_EXE}")
set(CMAKE_NM "${TOOLCHAIN_ROOT}/bin/${TRIPLE}-nm${TRIPLE_EXE}")
set(CMAKE_LINKER "${TOOLCHAIN_ROOT}/bin/${TRIPLE}-ld${TRIPLE_EXE}")

# Arm's 15.x layout keeps glibc and its headers in <root>/<triple>/libc, the
# compiler's built-in default sysroot; naming it explicitly keeps find_library
# and the compiler's own search in agreement.
set(CMAKE_SYSROOT "${TOOLCHAIN_ROOT}/${TRIPLE}/libc")
set(CMAKE_FIND_ROOT_PATH "${TOOLCHAIN_ROOT}/${TRIPLE}/libc")
set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)
# BOTH, not ONLY: the build's own dependencies (SentencePiece, installed under
# the source tree's .deps) live outside the sysroot and are passed as absolute
# hints; only lookups for host packages should ever leave the root, and none
# are expected here.
set(CMAKE_FIND_ROOT_PATH_MODE_LIBRARY BOTH)
set(CMAKE_FIND_ROOT_PATH_MODE_INCLUDE BOTH)
set(CMAKE_FIND_ROOT_PATH_MODE_PACKAGE BOTH)

# The try-compile links nothing, so asking for static linking there would fail
# before the toolchain is proven.
set(CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY)

# Fully static executables: no ld-linux or libc.so.6 exists on the R1's
# rootfs, so nemo-speech must not name a dynamic loader at runtime. -fopenmp
# links the static libgomp that ggml's OpenMP kernels reference, because ggml
# does not propagate its OpenMP link interface to executables; the same flag
# is passed through CMAKE_{C,CXX}_STANDARD_LIBRARIES on the configure line so
# it lands at the end of the link line, where static-archive symbols resolve.
set(CMAKE_EXE_LINKER_FLAGS_INIT "-static -fopenmp")