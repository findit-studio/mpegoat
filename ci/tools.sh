#!/bin/bash
# Builds the tools the `#[ignore]`d laws hold this crate's files against:
# the `lame` CLI and libmp3lame, then the `ffmpeg` and `ffprobe` CLIs over
# that libmp3lame, `avformat-tags` (`ci/avformat-tags.c`): what
# libavformat's API hands an application, the `mpg123` CLI, and
# `mpg123-tags` (`ci/mpg123-tags.c`): the tags libmpg123's API hands an
# application. Into one prefix.
#
# The laws compare bytes with what these tools write, so the versions are
# part of the laws. A package manager's FFmpeg moves with every release,
# and is a different one on each runner image; so CI builds each tool
# from its release tarball, pinned by version and checksum, and caches
# the prefix (the `differential` job of `.github/workflows/ci.yml`).
#
# It needs a C compiler, make and zlib's headers, and on x86 nasm; nothing
# else: FFmpeg is configured to look for no library but zlib and the
# libmp3lame built here.
set -euo pipefail

if [ "$#" -ne 1 ]; then
  echo "usage: $0 <prefix>" >&2
  exit 1
fi
mkdir -p "$1"
PREFIX="$(cd "$1" && pwd)"
# This script's directory, where `avformat-tags.c` and `mpg123-tags.c`
# lie.
HERE="$(cd "$(dirname "$0")" && pwd)"

LAME_VERSION="4.0"
# The release tarball's SHA-256, as Homebrew's `lame` 4.0 formula records
# it.
LAME_SHA256="3df5124d5ad3a98312ffd7ba6a9b36230e4f8a3e66d3ce0f425e336c32d216eb"

# The version mediaio builds (its `ci/ffmpeg.sh`), and the one whose
# source the modules' documentation cites by line.
FFMPEG_VERSION="9.0.1"
# The release tarball's SHA-256, as Homebrew's `ffmpeg` 9.0.1 formula
# records it.
FFMPEG_SHA256="cf38e0e28c7e5605942c4a77755349b0145804a397af37eb1fb4c77cb237f635"

# The decoder the laws read back with beside FFmpeg: the one most players
# on Linux decode MP3 with, and the reader whose rules for the LAME tag
# and for free format differ from FFmpeg's.
MPG123_VERSION="1.34.1"
# The release tarball's SHA-256, as Homebrew's `mpg123` 1.34.1 formula
# records it.
MPG123_SHA256="e96ff1978a60511fa2e23c06bcd056d81f57e2a11de7d3dcbbaca71975fcb0ad"

# Fails unless the file `$2` has the SHA-256 `$1`.
check() {
  if command -v sha256sum > /dev/null; then
    echo "$1  $2" | sha256sum -c -
  else
    echo "$1  $2" | shasum -a 256 -c -
  fi
}

if [ "$(uname)" = "Darwin" ]; then
  jobs="$(sysctl -n hw.ncpu)"
else
  jobs="$(nproc)"
fi

# Built under `TMPDIR`, which macOS's `mktemp -d` on its own does not
# heed: a caller chooses the disk the build tree lies on.
work="$(mktemp -d "${TMPDIR:-/tmp}/mpegoat-tools.XXXXXX")"
trap 'rm -rf "$work"' EXIT

curl -fsSL --retry 3 \
  "https://downloads.sourceforge.net/project/lame/lame/${LAME_VERSION}/lame-${LAME_VERSION}.tar.gz" \
  -o "$work/lame.tar.gz"
check "$LAME_SHA256" "$work/lame.tar.gz"
tar -xzf "$work/lame.tar.gz" -C "$work"
(
  cd "$work/lame-${LAME_VERSION}"
  # A static libmp3lame, so the `ffmpeg` built below carries it and the
  # cached prefix depends on nothing outside itself. The laws encode and
  # never decode, so LAME's decoder (libmpg123) is left out.
  #
  # Two answers are given to configure, and two flags to the compiler:
  #
  # - `am_cv_func_iconv_works=yes`: the law E3 holds LAME to the UTF-16
  #   text frames its program writes where it is built with iconv — as
  #   Homebrew's is, and every distribution's. configure's own test of
  #   iconv turns macOS's down, and LAME 4.0's program then neither
  #   converts nor compiles (`frontend/parse.c` calls `setlocale` with
  #   its header left out). So iconv is used, on every runner alike.
  # - `ac_cv_prog_cc_c23=no` and `-Wno-implicit-function-declaration`:
  #   that same program calls ID3 functions `lame.h` no longer declares,
  #   which C23 refuses and earlier C lets by with this flag — Homebrew's
  #   formula builds it so (https://sourceforge.net/p/lame/bugs/517/).
  # - `-Wno-incompatible-pointer-types`: `set_id3v2tag` in that program
  #   hands a UTF-8 string, typed as UTF-16 units, to
  #   `id3tag_set_textinfo_utf8`, which takes `char const *`. The bytes
  #   are the UTF-8 ones whatever the type says; clang warns of it, and
  #   GCC 14 on (Ubuntu 26.04's) refuses it unless told otherwise.
  ac_cv_prog_cc_c23=no am_cv_func_iconv_works=yes ./configure \
    CFLAGS="-O2 -Wno-implicit-function-declaration -Wno-incompatible-pointer-types" \
    --prefix="$PREFIX" \
    --disable-shared \
    --enable-static \
    --disable-decoder \
    --disable-gtktest \
    --disable-dependency-tracking
  make -j"$jobs"
  make install
)

curl -fsSL --retry 3 "https://ffmpeg.org/releases/ffmpeg-${FFMPEG_VERSION}.tar.xz" \
  -o "$work/ffmpeg.tar.xz"
check "$FFMPEG_SHA256" "$work/ffmpeg.tar.xz"
tar -xJf "$work/ffmpeg.tar.xz" -C "$work"
(
  cd "$work/ffmpeg-${FFMPEG_VERSION}"
  # configure finds libmp3lame by its header and its library, not through
  # pkg-config. `--disable-autodetect`: no library the runner happens to
  # have is linked, so the build is the same one everywhere — but zlib,
  # which the PNG encoder the laws make their cover pictures with is
  # built on.
  ./configure \
    --prefix="$PREFIX" \
    --extra-cflags="-I$PREFIX/include" \
    --extra-ldflags="-L$PREFIX/lib" \
    --disable-autodetect \
    --enable-zlib \
    --enable-libmp3lame \
    --disable-ffplay \
    --disable-doc \
    --disable-debug
  make -j"$jobs"
  make install
)

curl -fsSL --retry 3 \
  "https://www.mpg123.de/download/mpg123-${MPG123_VERSION}.tar.bz2" \
  -o "$work/mpg123.tar.bz2"
check "$MPG123_SHA256" "$work/mpg123.tar.bz2"
tar -xjf "$work/mpg123.tar.bz2" -C "$work"
(
  cd "$work/mpg123-${MPG123_VERSION}"
  # The laws decode to standard output (`-s`) and play nothing: no audio
  # output module is looked for, and the program is linked against its
  # own static library, so the prefix depends on nothing outside itself.
  ./configure \
    --prefix="$PREFIX" \
    --disable-shared \
    --enable-static \
    --with-audio=dummy \
    --with-default-audio=dummy \
    --disable-network \
    --disable-dependency-tracking
  make -j"$jobs"
  make install
)

# The laws read the tags as libmpg123's API hands them to an application,
# not as the `mpg123` program displays them: linked against the static
# library built above, so it is that version's.
"${CC:-cc}" -O2 -I"$PREFIX/include" "$HERE/mpg123-tags.c" "$PREFIX/lib/libmpg123.a" -lm \
  -o "$PREFIX/bin/mpg123-tags"

# And as libavformat's API hands them, linked against the static FFmpeg
# libraries built above: each library's own flags, as its pkg-config file
# states them — a static build lists there what it needs, frameworks on
# macOS among them — in the order they link, read without pkg-config.
libs=""
for lib in libavformat libavcodec libswresample libavutil; do
  libs="$libs $(sed -n 's/^Libs: -L${libdir} *//p' "$PREFIX/lib/pkgconfig/$lib.pc")"
done
# Word-split on purpose: the flags are many.
# shellcheck disable=SC2086
"${CC:-cc}" -O2 -I"$PREFIX/include" "$HERE/avformat-tags.c" -L"$PREFIX/lib" $libs \
  -o "$PREFIX/bin/avformat-tags"

"$PREFIX/bin/lame" --version | head -n 1
"$PREFIX/bin/ffmpeg" -hide_banner -version | head -n 1
"$PREFIX/bin/ffprobe" -hide_banner -version | head -n 1
"$PREFIX/bin/ffmpeg" -hide_banner -encoders | grep libmp3lame
"$PREFIX/bin/mpg123" --version
