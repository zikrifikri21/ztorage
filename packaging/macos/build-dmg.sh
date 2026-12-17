#!/usr/bin/env bash
# Builds a universal (Apple Silicon + Intel) Ztorage.app and wraps it in a .dmg. Run on macOS: ./packaging/macos/build-dmg.sh 0.1.0
# The app is ad-hoc signed, not notarized (notarization needs a paid Apple Developer account); see README for the first-launch step.
set -euo pipefail
VERSION="${1:?usage: build-dmg.sh <version>}"
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin

APP=dist/Ztorage.app
rm -rf dist
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" dist/dmg
lipo -create -output "$APP/Contents/MacOS/Ztorage" \
  target/aarch64-apple-darwin/release/ztorage target/x86_64-apple-darwin/release/ztorage
cp assets/icon.icns "$APP/Contents/Resources/icon.icns"
sed "s/__VERSION__/$VERSION/g" packaging/macos/Info.plist > "$APP/Contents/Info.plist"
codesign --force --deep --sign - "$APP"

cp -R "$APP" dist/dmg/
ln -s /Applications dist/dmg/Applications
hdiutil create -volname "Ztorage" -srcfolder dist/dmg -ov -format UDZO "dist/Ztorage-$VERSION-macos-universal.dmg"
echo "Built dist/Ztorage-$VERSION-macos-universal.dmg"
