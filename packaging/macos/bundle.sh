#!/bin/bash
# Wrap a ClaudesMacro binary in an app bundle: bundle.sh <binary> <version> <output .app>
#
# macOS ties the Screen Recording / Accessibility / Input Monitoring permissions to an app, so the
# macro has to be one. The bundle gets an ad-hoc signature: it identifies the app to macOS but is
# not an Apple developer signature, so Gatekeeper still asks before the first start.
set -euo pipefail

if [ "$#" -ne 3 ]; then
    echo "usage: $0 <binary> <version> <output .app>" >&2
    exit 2
fi
binary=$1
version=$2
app=$3
here=$(cd "$(dirname "$0")" && pwd)

rm -rf "$app"
mkdir -p "$app/Contents/MacOS"
cp "$binary" "$app/Contents/MacOS/ClaudesMacro"
chmod 755 "$app/Contents/MacOS/ClaudesMacro"
sed "s/__VERSION__/$version/g" "$here/Info.plist" > "$app/Contents/Info.plist"

if command -v codesign >/dev/null 2>&1; then
    codesign --force --sign - "$app"
fi
echo "Created $app (version $version)"
