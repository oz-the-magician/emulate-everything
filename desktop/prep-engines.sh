#!/bin/bash
# Prepares the bundled native engines before the app is built (runs on the Mac).
# PPSSPP: draw below the camera notch on MacBooks that have one (otherwise the top of the
# pause menu disappears under it), then re-sign the engine so macOS still lets it start.
set -e
cd "$(dirname "$0")"
APP="engines-native/ppsspp/PPSSPPSDL.app"
[ -d "$APP" ] || { echo "prep-engines: $APP not found, skipping"; exit 0; }
PLIST="$APP/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :NSPrefersDisplaySafeAreaCompatibilityMode true" "$PLIST" 2>/dev/null \
  || /usr/libexec/PlistBuddy -c "Add :NSPrefersDisplaySafeAreaCompatibilityMode bool true" "$PLIST"
xattr -dr com.apple.quarantine "$APP" 2>/dev/null || true
codesign --force --deep -s - "$APP"
echo "prep-engines: PPSSPP ready (below the camera notch, signed)"
