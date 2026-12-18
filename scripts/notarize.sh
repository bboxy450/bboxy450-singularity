#!/bin/sh
# bboxy450-term — https://github.com/bboxy450/bboxy450-term
# LicenseRef-bboxy450-Software-License-1.0-Draft; retain accurate source credit on reuse.
# Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
#
# Notarize a signed Singularity.app in place: Developer ID signature, Apple
# notary ticket, stapled. `make release` runs this before zipping; there is no
# unnotarized release.
#
#   sh scripts/notarize.sh BUNDLE.app TEAM VERSION REQUIREMENT
#
# The team's Developer ID Application certificate is cloud-managed (Apple holds
# the key), so plain codesign cannot use it. Xcode can: we wrap the bundle in a
# minimal .xcarchive and export it with method developer-id. destination=upload
# signs it in the cloud and submits it to the notary service through the Apple
# account signed in to Xcode (no notarytool profile or API key on disk), and
# -exportNotarizedApp returns the stapled app once Apple accepts it.
# Adapted from Tachyon's release.sh (https://github.com/Gonzih/tachyon), the same
# team and the same cloud-signing route.
#
# Every executable in the bundle must already carry the hardened runtime
# (`make bundle` signs them); Xcode re-signs a runtime-less loose executable
# after sealing the app, which breaks the seal.
set -eu
bundle=$1 team=$2 version=$3 requirement=$4
id=$(plutil -extract CFBundleIdentifier raw "$bundle/Contents/Info.plist")
work=$(mktemp -d "${TMPDIR:-/tmp}/notarize.XXXXXX")
trap 'rm -rf "$work"' EXIT
archive="$work/Singularity.xcarchive"
mkdir -p "$archive/Products/Applications"
ditto "$bundle" "$archive/Products/Applications/Singularity.app"
cat >"$archive/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>ArchiveVersion</key><integer>2</integer>
  <key>CreationDate</key><date>$(date -u +%Y-%m-%dT%H:%M:%SZ)</date>
  <key>Name</key><string>Singularity</string>
  <key>SchemeName</key><string>Singularity</string>
  <key>ApplicationProperties</key><dict>
    <key>ApplicationPath</key><string>Applications/Singularity.app</string>
    <key>CFBundleIdentifier</key><string>$id</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>Team</key><string>$team</string>
  </dict>
</dict></plist>
PLIST
cat >"$work/upload.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>method</key><string>developer-id</string>
  <key>teamID</key><string>$team</string>
  <key>signingStyle</key><string>automatic</string>
  <key>destination</key><string>upload</string>
</dict></plist>
PLIST
echo "notarize: Developer ID signing and upload ($id $version)"
xcodebuild -exportArchive -archivePath "$archive" -exportOptionsPlist "$work/upload.plist" \
  -exportPath "$work/upload" -allowProvisioningUpdates >"$work/upload.log" 2>&1 \
  || { tail -20 "$work/upload.log" >&2; exit 1; }
grep -q 'EXPORT SUCCEEDED' "$work/upload.log"
# Apple usually answers in two to five minutes; give up after 30.
i=0
until xcodebuild -exportNotarizedApp -archivePath "$archive" -exportPath "$work/notarized" >"$work/wait.log" 2>&1; do
  grep -q 'processing and not ready' "$work/wait.log" || { cat "$work/wait.log" >&2; exit 1; }
  i=$((i + 1)); [ "$i" -lt 90 ] || { echo 'notarize: no verdict after 30 minutes' >&2; exit 1; }
  sleep 20
done
app="$work/notarized/Singularity.app"
xcrun stapler validate "$app"
spctl -a -vv --type exec "$app" 2>&1 | grep -q 'source=Notarized Developer ID'
codesign --verify --deep --strict "$app"
# Keychain items made by earlier builds record their requirement; keep meeting it.
codesign --verify --strict -R "=$requirement" "$app"
test "$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")" = "$version"
rm -rf "$bundle"
ditto "$app" "$bundle"
echo "notarize: $bundle is Developer ID signed, notarized and stapled (after ~$((i * 20)) s)"
