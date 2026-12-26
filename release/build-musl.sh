#!/bin/sh
# Builds `mergus` for one musl target inside Alpine, whose C and C++ toolchain targets musl
# natively (MG-REQ-1601). The release and every pull request build with it, so that what breaks
# the first is seen in the second:
#
#   docker run --rm -v "$PWD:/src" -w /src alpine:3.22 sh release/build-musl.sh <target> [--release]
set -eu

target="$1"
shift

apk add --no-cache build-base cmake rustup
rustup-init -y --profile minimal --default-toolchain none
. "$HOME/.cargo/env"
# #831: the rustup of Alpine 3.22 cannot install the toolchain of `rust-toolchain.toml` without
# its name, so the channel is read from that file.
channel="$(sed -n 's/^channel = "\(.*\)"$/\1/p' rust-toolchain.toml)"
if [ -z "$channel" ]; then
  echo "rust-toolchain.toml names no channel" >&2
  exit 1
fi
rustup toolchain install "$channel" --profile minimal --target "$target"
# MG-REQ-1601: on arm64, GCC calls the outline atomics of `libgcc` by default. The static link of
# Rust has only some of them, and the vendored C of `libdbus-sys` needs another
# (`__aarch64_ldadd4_sync`), so the C and C++ use inline atomics.
case "$target" in
  aarch64-*) export CFLAGS=-mno-outline-atomics CXXFLAGS=-mno-outline-atomics ;;
esac
cargo build --locked --target "$target" -p mergus-cli "$@"
for binary in target/"$target"/*/mergus; do
  if readelf -l "$binary" | grep -q INTERP; then
    echo "$binary is not statically linked" >&2
    exit 1
  fi
done
