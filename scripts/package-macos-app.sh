#!/usr/bin/env bash
# Builds shed-ui.app with the desktop app and its service into dist/. It is signed for this Mac only unless
# CODESIGN_IDENTITY names a certificate; it is not notarized.
#
# Usage: scripts/package-macos-app.sh [OUT-DIR]
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
out="${1:-$root/dist}"
cd "$root"
version="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)"
target_dir="${CARGO_TARGET_DIR:-$root/target}"

cargo build --release -p shed-ui-desktop -p shed-ui-service --bins

app="$out/shed-ui.app"
rm -rf "${app:?}"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$target_dir/release/shed-ui" "$target_dir/release/shed-ui-service" "$app/Contents/MacOS/"
for helper in Voice/shed-ui-voice Snap/shed-ui-snap Jar/shed-ui-jar; do
    package="$root/apple/${helper%/*}"
    swift build --package-path "$package" -c release --product "${helper#*/}"
    cp "$(swift build --package-path "$package" -c release --show-bin-path)/${helper#*/}" "$app/Contents/MacOS/"
done

icons="$(mktemp -d)/shed-ui.iconset"
mkdir -p "$icons"
trap 'rm -rf "$(dirname "${icons:?}")"' EXIT
draw() {
    art="$root/apple/macos-icon.png"
    [ "$1" -gt 64 ] || art="$root/apple/macos-icon-small.png"
    sips -z "$1" "$1" "$art" --out "$icons/icon_$2.png" >/dev/null
}
# Below 64 pixels macOS puts any picture of its own into a grey frame. Without one it shrinks that of 64.
draw 64 32x32@2x
for size in 128 256 512; do
    draw "$size" "${size}x${size}"
    draw "$((size * 2))" "${size}x${size}@2x"
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/shed-ui.icns"

cat >"$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key><string>en</string>
	<key>CFBundleDisplayName</key><string>shed-ui</string>
	<key>CFBundleExecutable</key><string>shed-ui</string>
	<key>CFBundleIconFile</key><string>shed-ui</string>
	<key>CFBundleIdentifier</key><string>dev.shed.ui.desktop</string>
	<key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
	<key>CFBundleName</key><string>shed-ui</string>
	<key>CFBundlePackageType</key><string>APPL</string>
	<key>CFBundleShortVersionString</key><string>$version</string>
	<key>CFBundleVersion</key><string>$version</string>
	<key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
	<key>LSMinimumSystemVersion</key><string>15.0</string>
	<key>NSAppTransportSecurity</key><dict><key>NSAllowsArbitraryLoadsInWebContent</key><true/></dict>
	<key>NSHighResolutionCapable</key><true/>
	<key>NSMicrophoneUsageDescription</key><string>Dictate prompts. Speech is written down on this Mac.</string>
</dict>
</plist>
EOF
plutil -lint -s "$app/Contents/Info.plist"
identity="${CODESIGN_IDENTITY:--}"
rights="$root/apple/macos.entitlements"
for part in shed-ui-service shed-ui-snap shed-ui-jar; do
    codesign --force --options runtime --sign "$identity" "$app/Contents/MacOS/$part"
done
codesign --force --options runtime --entitlements "$rights" --sign "$identity" "$app/Contents/MacOS/shed-ui-voice"
codesign --force --options runtime --entitlements "$rights" --sign "$identity" "$app"
codesign --verify --strict "$app"
echo "$app"
