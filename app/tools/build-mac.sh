#!/usr/bin/env bash
# Run on an Apple silicon Mac with Rust, the Command Line Tools and protoc (set PROTOC, or have
# it on PATH). Builds dist/Grapevine.app, signed ad hoc: private testing only.
set -euo pipefail
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=${MACOSX_DEPLOYMENT_TARGET:-11.0}
export PROTOC=${PROTOC:-$(command -v protoc)}
export OPENSSL_LIB_DIR=$PWD/tools/no-openssl OPENSSL_INCLUDE_DIR=$PWD/tools/no-openssl
cargo test --locked
cargo build --release --locked

app=dist/Grapevine.app
build=$(<src/build_number)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/grapevine "$app/Contents/MacOS/"

icons=$(mktemp -d)/grapevine.iconset
mkdir -p "$icons"
for size in 16 32 128 256 512; do
    sips -z $size $size src/icons/grapevine-v2.png --out "$icons/icon_${size}x$size.png" >/dev/null
    sips -z $((size * 2)) $((size * 2)) src/icons/grapevine-v2.png --out "$icons/icon_${size}x$size@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/grapevine.icns"
rm -rf "$(dirname "$icons")"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
    <key>CFBundleName</key><string>Grapevine</string>
    <key>CFBundleIdentifier</key><string>net.uhlix.grapevine</string>
    <key>CFBundleExecutable</key><string>grapevine</string>
    <key>CFBundleIconFile</key><string>grapevine</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>${version%%-*}</string>
    <key>CFBundleVersion</key><string>$build</string>
    <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
    <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign --force --sign - "$app"
codesign --verify --strict "$app"
ditto -c -k --keepParent "$app" "dist/Grapevine-$version-$build-arm64.zip"
# A disk image to drag the app from into Applications.
dmg="dist/Grapevine-$version-$build-arm64.dmg"
stage=$(mktemp -d)
ditto "$app" "$stage/Grapevine.app"
ln -s /Applications "$stage/Applications"
hdiutil create -volname Grapevine -srcfolder "$stage" -ov -format UDZO "$dmg" >/dev/null
rm -rf "$stage"
hdiutil verify "$dmg" >/dev/null
echo "Built $app ($version build $build, macOS $MACOSX_DEPLOYMENT_TARGET or later)"
