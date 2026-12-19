#!/usr/bin/env bash
# Builds the desktop app (tuner-mic) and archives it into target/app/, for the release.
#
#   ./installer/app/package.sh
#
# The archive is made here, not by the release job, because CI artifacts lose the executable bit.
set -euo pipefail
cd "$(dirname "$0")/../.."

out=target/app
rm -rf "$out"
mkdir -p "$out"

case "$(uname -s)" in
  Darwin)
    export MACOSX_DEPLOYMENT_TARGET=11.0
    for target in x86_64-apple-darwin aarch64-apple-darwin; do
      cargo build --release -p tuner-mic --target "$target"
    done
    app="$out/Guitar Tuner.app"
    mkdir -p "$app/Contents/MacOS"
    lipo -create -output "$app/Contents/MacOS/tuner-mic" \
      target/x86_64-apple-darwin/release/tuner-mic target/aarch64-apple-darwin/release/tuner-mic
    version=$(sed -nE 's/^version = "([^"]*)"/\1/p' tuner-mic/Cargo.toml | head -n 1)
    # macOS only lets an app record if it says why.
    cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>com.hamelatoire.open-guitar-tuner.app</string>
  <key>CFBundleName</key><string>Guitar Tuner</string>
  <key>CFBundleExecutable</key><string>tuner-mic</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>Guitar Tuner listens to your instrument to find its pitch.</string>
</dict>
</plist>
PLIST
    plutil -lint "$app/Contents/Info.plist"
    codesign --force --sign - "$app"
    codesign --verify --strict "$app"
    ditto -c -k --keepParent "$app" "$out/open-guitar-tuner-app-macos-universal.zip"
    rm -rf "$app"
    ;;
  Linux)
    cargo build --release -p tuner-mic
    # x86_64 keeps its name; an ARM64 build is open-guitar-tuner-app-linux-arm64.tar.gz.
    suffix=
    [[ $(uname -m) == aarch64 ]] && suffix=-arm64
    tar -czf "$out/open-guitar-tuner-app-linux$suffix.tar.gz" -C target/release tuner-mic
    ;;
  *)
    cargo build --release -p tuner-mic
    (cd target/release && 7z a -tzip ../app/open-guitar-tuner-app-windows.zip tuner-mic.exe)
    ;;
esac
ls -l "$out"
