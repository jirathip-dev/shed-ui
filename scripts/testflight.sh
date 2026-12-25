#!/usr/bin/env bash
# Signs the iOS app with Apple's cloud signing and sends it to TestFlight.
#
# Usage: scripts/testflight.sh export|upload
# It needs ASC_KEY_ID, ASC_ISSUER_ID and ASC_KEY_P8, an App Store Connect key with the Admin role; the last may be base64.
set -euo pipefail

mode="${1:-}"
case "$mode" in
    export | upload) ;;
    *) sed -n '2,5p' "$0"; exit 2 ;;
esac
: "${ASC_KEY_ID:?}" "${ASC_ISSUER_ID:?}" "${ASC_KEY_P8:?}"

cd "$(dirname "$0")/.."
bundle=com.jirathip.shedui
group="group.$bundle"
out="$PWD/target/testflight"
work="$(mktemp -d)"
log="$work/xcodebuild.log"
keychain="$work/sign.keychain-db"
before="$(security default-keychain -d user | tr -d '" ')"
known=()
while IFS= read -r line; do known+=("$(tr -d '" ' <<<"$line")"); done < <(security list-keychains -d user)

finish() {
    local status=$?
    if [ "$status" != 0 ] && [ -f "$log" ]; then
        if grep -qiE 'cloud signing permission|no signing certificate|not have permission' "$log"; then
            echo "The App Store Connect key cannot sign. It needs the Admin role." >&2
        fi
        if grep -qiE 'No profiles for|App Group' "$log"; then
            echo "Add the App Group $group at developer.apple.com, and give it to $bundle, $bundle.share and $bundle.widgets." >&2
        fi
    fi
    security default-keychain -d user -s "$before" || true
    security list-keychains -d user -s "${known[@]}" || true
    security delete-keychain "$keychain" 2>/dev/null || true
    rm -rf "${work:?}"
    exit "$status"
}
trap finish EXIT

pass="$(uuidgen)"
security create-keychain -p "$pass" "$keychain"
security set-keychain-settings -lut 3600 "$keychain"
security unlock-keychain -p "$pass" "$keychain"
security list-keychains -d user -s "$keychain" "${known[@]}"
security default-keychain -d user -s "$keychain"

export ASC_KEY_PATH="$work/key.p8"
umask 077
case "$ASC_KEY_P8" in
    *"-----BEGIN"*) printf '%s\n' "$ASC_KEY_P8" >"$ASC_KEY_PATH" ;;
    *) printf '%s' "$ASC_KEY_P8" | base64 --decode >"$ASC_KEY_PATH" ;;
esac
token="$(swift scripts/asc-token.swift)"

api() {
    curl -gsS --fail-with-body -H "Authorization: Bearer $token" -H 'Content-Type: application/json' \
        "https://api.appstoreconnect.apple.com/v1/$1" "${@:2}"
}

named() {
    api "bundleIds?filter[identifier]=$1&fields[bundleIds]=identifier,seedId" |
        jq -r --arg id "$1" --arg want "$2" '.data | map(select(.attributes.identifier == $id))[0] | if $want == "id" then .id else .attributes.seedId end // empty'
}

allow() {
    local id
    id="$(named "$1" id)"
    if [ -z "$id" ]; then
        id="$(jq -n --arg id "$1" '{data: {type: "bundleIds", attributes: {identifier: $id, name: ($id | gsub("\\."; " ")), platform: "IOS"}}}' |
            api bundleIds -X POST -d @- | jq -r '.data.id')"
        echo "Registered $1"
    fi
    api "bundleIds/$id/bundleIdCapabilities" >"$work/can.json"
    for can in "${@:2}"; do
        jq -e --arg can "$can" '.data | any(.attributes.capabilityType == $can)' "$work/can.json" >/dev/null && continue
        jq -n --arg id "$id" --arg can "$can" '{data: {type: "bundleIdCapabilities", attributes: {capabilityType: $can},
            relationships: {bundleId: {data: {type: "bundleIds", id: $id}}}}}' |
            api bundleIdCapabilities -X POST -d @- >/dev/null
        echo "Turned $can on for $1"
    done
}

allow "$bundle" APP_GROUPS PUSH_NOTIFICATIONS
allow "$bundle.share" APP_GROUPS
allow "$bundle.widgets" APP_GROUPS
team="$(named "$bundle" seed)"
app="$(api "apps?filter[bundleId]=$bundle&fields[apps]=bundleId" |
    jq -r --arg id "$bundle" '.data | map(select(.attributes.bundleId == $id))[0].id // empty')"
if [ -z "$app" ]; then
    echo "There is no app for $bundle yet. Add it at appstoreconnect.apple.com, Apps, New App: iOS, SKU shed-ui-ios." >&2
    exit 1
fi
last="$(api "builds?filter[app]=$app&sort=-uploadedDate&limit=1&fields[builds]=version" | jq -r '.data[0].attributes.version // "0"')"

rm -rf "$out"
mkdir -p "$out"
archive="$out/shed-ui.xcarchive"
(cd apple/App && xcodegen generate)
xcodebuild archive -skipMacroValidation -project apple/App/ShedUI.xcodeproj -scheme ShedUI -destination generic/platform=iOS \
    -archivePath "$archive" CODE_SIGNING_ALLOWED=NO CURRENT_PROJECT_VERSION="$((last + 1))" 2>&1 | tee "$log"
built="$archive/Products/Applications/shed-ui.app"
codesign --force --sign - --entitlements apple/App/Share.entitlements "$built/PlugIns/ShedUIShare.appex"
codesign --force --sign - --entitlements apple/App/Widgets.entitlements "$built/PlugIns/ShedUIWidgets.appex"
codesign --force --sign - --entitlements apple/App/App.entitlements "$built"

plist="$work/export.plist"
plutil -create xml1 "$plist"
plutil -insert method -string app-store-connect "$plist"
plutil -insert destination -string "$mode" "$plist"
plutil -insert signingStyle -string automatic "$plist"
plutil -insert teamID -string "$team" "$plist"
plutil -insert manageAppVersionAndBuildNumber -bool false "$plist"
xcodebuild -exportArchive -archivePath "$archive" -exportOptionsPlist "$plist" -exportPath "$out/export" \
    -allowProvisioningUpdates -authenticationKeyPath "$ASC_KEY_PATH" -authenticationKeyID "$ASC_KEY_ID" \
    -authenticationKeyIssuerID "$ASC_ISSUER_ID" 2>&1 | tee -a "$log"
echo "Build $((last + 1)): $mode done. https://appstoreconnect.apple.com/apps/$app/testflight/ios"
