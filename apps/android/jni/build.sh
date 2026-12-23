#!/bin/sh
# Builds libstillmoves_jni.so for arm64-v8a and x86_64 into $1 (default: app/build/rustJniLibs).
# Needs: rustup targets aarch64-linux-android and x86_64-linux-android, and the NDK (sdkmanager "ndk;29.0.14206865").
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$here/../app/build/rustJniLibs}
ndk=${ANDROID_NDK_HOME:-$HOME/Android/Sdk/ndk/29.0.14206865}
bin=$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin
api=29
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$here/target}
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$bin/aarch64-linux-android$api-clang
export CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER=$bin/x86_64-linux-android$api-clang
# 16 KiB page alignment, which Android 15+ devices with 16 KiB pages need
export RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"
locked=; [ -f "$here/Cargo.lock" ] && locked=--locked
for pair in aarch64-linux-android:arm64-v8a x86_64-linux-android:x86_64; do
  triple=${pair%%:*}; abi=${pair##*:}
  nice -n 10 cargo build --release $locked -j 6 --manifest-path "$here/Cargo.toml" --target "$triple"
  mkdir -p "$out/$abi"
  cp "$CARGO_TARGET_DIR/$triple/release/libstillmoves_jni.so" "$out/$abi/"
done
