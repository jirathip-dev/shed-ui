#!/usr/bin/env bash
# Builds the Rust client for iOS and its Swift bindings into apple/ShedFFI. Both are generated and git-ignored;
# run it again after a change to the core, client or ffi crate.
#
# Usage: scripts/build-apple-ffi.sh [--release] [--platforms ios,ios-sim]
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
pkg="$root/apple/ShedFFI"
profile=debug
flags=()
platforms="ios,ios-sim"
while (($#)); do
    case "$1" in
        --release) profile=release; flags=(--release) ;;
        --platforms) platforms="${2:?--platforms needs a list}"; shift ;;
        -h | --help) sed -n '2,5p' "$0"; exit 0 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
    shift
done

export IPHONEOS_DEPLOYMENT_TARGET=26.0
cd "$root"
target_dir="${CARGO_TARGET_DIR:-$root/target}"
work="$(mktemp -d)"
trap 'rm -rf "${work:?}"' EXIT
mkdir -p "$work/headers" "$pkg/Sources/ShedFFI"

cargo build -p shed-ui-ffi --lib ${flags[@]+"${flags[@]}"}
cargo run -q -p shed-ui-ffi --features bindgen --bin uniffi-bindgen -- generate \
    --library "$target_dir/$profile/libshed_ui_ffi.dylib" --language swift --out-dir "$work/gen"
cp "$work/gen/shed_ui_ffiFFI.h" "$work/headers/"
cp "$work/gen/shed_ui_ffiFFI.modulemap" "$work/headers/module.modulemap"

libraries=()
IFS=, read -r -a wanted <<<"$platforms"
for platform in "${wanted[@]}"; do
    case "$platform" in
        ios) target=aarch64-apple-ios ;;
        ios-sim) target=aarch64-apple-ios-sim ;;
        *) echo "unknown platform: $platform (ios, ios-sim)" >&2; exit 2 ;;
    esac
    cargo build -p shed-ui-ffi --lib --target "$target" ${flags[@]+"${flags[@]}"}
    libraries+=(-library "$target_dir/$target/$profile/libshed_ui_ffi.a" -headers "$work/headers")
done

rm -rf "$pkg/ShedFFIRust.xcframework"
xcodebuild -create-xcframework "${libraries[@]}" -output "$pkg/ShedFFIRust.xcframework" >/dev/null
cp "$work/gen/shed_ui_ffi.swift" "$pkg/Sources/ShedFFI/shed_ui_ffi.swift"
echo "$pkg is ready"
