#!/usr/bin/env bash
# Same as build-android-core.ps1 for Linux/macOS/Git Bash.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
if [ -z "${ANDROID_NDK_HOME:-}" ]; then
  sdk="${ANDROID_HOME:-${LOCALAPPDATA:+$LOCALAPPDATA/Android/Sdk}}"
  export ANDROID_NDK_HOME="$(ls -d "${sdk:-$HOME/Android/Sdk}"/ndk/*/ | sort | tail -1)"
fi
jni=apps/mobile/app/src/main/jniLibs
kt=apps/mobile/app/src/main/java

cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -t x86 -o "$jni" build --profile android -p ztorage-ffi
find "$jni" -name libcrc_fast.so -delete # stray dependency cdylib
cargo build -p ztorage-ffi
lib=$(ls target/debug/ztorage_ffi.dll target/debug/libztorage_ffi.so target/debug/libztorage_ffi.dylib 2>/dev/null | head -1)
cargo run -q -p ztorage-ffi --bin uniffi-bindgen -- generate --library "$lib" --language kotlin --no-format --out-dir "$kt"
