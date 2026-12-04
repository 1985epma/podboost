#!/bin/zsh
# Builds in release mode and assembles PodBoost.app (ad-hoc signed).
set -euo pipefail
cd "${0:A:h}"

cargo build --release

APP="dist/PodBoost.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/podboost "$APP/Contents/MacOS/PodBoost"

cp Info.plist "$APP/Contents/Info.plist"

codesign --force --sign - "$APP"
echo "Done: $APP"
