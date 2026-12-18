# Builds ztorage-ffi for Android (.so per ABI) and generates the Kotlin bindings into apps/mobile.
# Needs: rustup android targets, cargo-ndk, Android NDK (ANDROID_NDK_HOME, or the newest one under the SDK's ndk folder).
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
if (-not $env:ANDROID_NDK_HOME) {
    $sdk = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { "$env:LOCALAPPDATA\Android\Sdk" }
    $env:ANDROID_NDK_HOME = (Get-ChildItem "$sdk\ndk" -Directory | Sort-Object Name | Select-Object -Last 1).FullName
}
$jni = 'apps/mobile/app/src/main/jniLibs'
$kt = 'apps/mobile/app/src/main/java'

cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -t x86 -o $jni build --profile android -p ztorage-ffi
if ($LASTEXITCODE) { throw 'cargo ndk failed' }

# Bindings come from a host build (the release .so is stripped of the metadata bindgen reads).
cargo build -p ztorage-ffi
if ($LASTEXITCODE) { throw 'host build failed' }
$lib = Get-ChildItem target/debug -File | Where-Object { $_.Name -in 'ztorage_ffi.dll', 'libztorage_ffi.so', 'libztorage_ffi.dylib' } | Select-Object -First 1
cargo run -q -p ztorage-ffi --bin uniffi-bindgen -- generate --library $lib.FullName --language kotlin --no-format --out-dir $kt
if ($LASTEXITCODE) { throw 'uniffi-bindgen failed' }
Remove-Item "$jni/*/libcrc_fast.so" -ErrorAction SilentlyContinue # stray cdylib of a dependency, not needed at runtime
