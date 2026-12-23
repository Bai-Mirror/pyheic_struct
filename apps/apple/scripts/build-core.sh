#!/bin/sh
# Builds the Rust core (../../core, read only; or CORE=<folder>, for example one unpacked with `git archive <commit> core`) into Engine/Frameworks/StillMovesCore.xcframework
# for iPhone, iPhone simulator and Mac. Needs: rustup target add aarch64-apple-ios aarch64-apple-ios-sim
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
core=${CORE:-$here/../../core}
out=$here/Engine/Frameworks
export CARGO_TARGET_DIR="$here/.build/core"
export IPHONEOS_DEPLOYMENT_TARGET=18.0 MACOSX_DEPLOYMENT_TARGET=15.0
headers=$CARGO_TARGET_DIR/headers
mkdir -p "$headers" "$out"
cp "$core/crates/motion-ffi/include/stillmoves.h" "$headers/"
printf 'module CStillMoves {\n  header "stillmoves.h"\n  export *\n}\n' > "$headers/module.modulemap"
set --
for t in aarch64-apple-ios aarch64-apple-ios-sim aarch64-apple-darwin; do
  cargo rustc --manifest-path "$core/Cargo.toml" -j 4 -p motion-ffi --lib --crate-type staticlib --release --locked --target "$t"
  set -- "$@" -library "$CARGO_TARGET_DIR/$t/release/libstillmoves.a" -headers "$headers"
done
rm -rf "$out/StillMovesCore.xcframework"
xcodebuild -create-xcframework "$@" -output "$out/StillMovesCore.xcframework"
