#!/bin/sh
# The FreeType that the hinting oracle asks (FONTHINT): the release whose hinter font_core carries, with the HarfBuzz that
# uharfbuzz brings, as one shared library. Installs nothing. Then put it in the place of freetype-py's own libfreetype.so
# (<python path>/freetype/libfreetype.so) and run gen_hint_kat.py or tests/hint_oracle.rs.
#
#   build_freetype.sh <FreeType source> <.../uharfbuzz/_harfbuzz.abi3.so> <out.so> [more cc flags, e.g. -DFT_DEBUG_LEVEL_TRACE]
set -eu
src=$1 hb=$2 out=$3
shift 3
cd "$src"
base=$(ls src/base/ft*.c | grep -v -e ftver -e ftmac -e fttrigon -e ftrfork -e ftoutln -e ftobjs -e ftstream -e ftutil \
    -e fthash -e ftgloadr -e ftcalc -e ftadvanc -e ftdbgmem -e ftcolor -e ftfntfmt -e ftlcdfil -e ftpsprop -e ftsnames \
    -e ftadvanc -e ftbase.h -e ftmd5 -e fterrors)
${CC:-cc} -O2 -shared -fPIC -Wl,-z,defs -Iinclude -DFT2_BUILD_LIBRARY -DFT_CONFIG_OPTION_USE_HARFBUZZ \
    -DFT_CONFIG_OPTION_USE_HARFBUZZ_DYNAMIC "-DFT_LIBHARFBUZZ=\"$hb\"" "$@" $base \
    src/autofit/autofit.c src/bdf/bdf.c src/bzip2/ftbzip2.c src/cache/ftcache.c src/cff/cff.c src/cid/type1cid.c \
    src/gzip/ftgzip.c src/hvf/hvf.c src/lzw/ftlzw.c src/pcf/pcf.c src/pfr/pfr.c src/psaux/psaux.c src/pshinter/pshinter.c \
    src/psnames/psnames.c src/raster/raster.c src/sdf/sdf.c src/sfnt/sfnt.c src/smooth/smooth.c src/svg/svg.c \
    src/truetype/truetype.c src/type1/type1.c src/type42/type42.c src/winfonts/winfnt.c -ldl -lm -o "$out"
