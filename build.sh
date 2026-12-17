#!/bin/sh
# Builds herdr-core for Termux on Android: aarch64-linux-android, bionic, PIE (what Termux can run; the upstream
# release is a static non-PIE musl binary that Android's linker refuses, see docs/termux.md).
#
#   ANDROID_NDK_HOME=<ndk> ZIG=<zig 0.16> GHOSTTY_DIR=<ghostty checkout> sh build.sh
#
# Needs cargo-ndk, the aarch64-linux-android rust target, an NDK (r28 used), Zig 0.16 (builds libghostty-vt) and a
# Ghostty checkout that has pkg/android-ndk (the pinned submodule is used when it is checked out; otherwise
# GHOSTTY_DIR is linked in as vendor/ghostty for the build and removed again).
# Output: target/aarch64-linux-android/release/herdr-core (copy it to ~/.local/bin/herdr-core in Termux).
set -eu
cd "$(dirname "$0")"
: "${ANDROID_NDK_HOME:?set ANDROID_NDK_HOME to the NDK}"
api=${GHOSTTY_ANDROID_API:-28}
linked=0
if [ ! -f vendor/ghostty/build.zig ]; then
  : "${GHOSTTY_DIR:?vendor/ghostty is empty: run git submodule update --init, or set GHOSTTY_DIR}"
  rmdir vendor/ghostty 2>/dev/null || true
  ln -sfn "$GHOSTTY_DIR" vendor/ghostty
  linked=1
fi
trap '[ "$linked" = 1 ] && rm -f vendor/ghostty && mkdir -p vendor/ghostty' EXIT
# No LTO: a one-target build for a phone does not need the release profile's fat LTO (a few minutes, not tens).
CARGO_PROFILE_RELEASE_LTO=${CARGO_PROFILE_RELEASE_LTO:-off} CARGO_PROFILE_RELEASE_CODEGEN_UNITS=${CARGO_PROFILE_RELEASE_CODEGEN_UNITS:-16} \
GHOSTTY_ANDROID_API=$api \
  cargo ndk -t arm64-v8a -P "$api" build --release -p herdr-core
ls -l target/aarch64-linux-android/release/herdr-core
