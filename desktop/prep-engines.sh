#!/bin/bash
# Prepares the bundled native engines before the app is built (runs on the Mac).
# PPSSPP: draw below the camera notch on MacBooks that have one (otherwise the top of the
# pause menu disappears under it), then re-sign the engine so macOS still lets it start.
set -e
cd "$(dirname "$0")"
# Built-in PPSSPP core ("path B"): files downloaded from the internet are blocked by macOS until
# the quarantine mark is removed and the library is signed for this computer.
CORE="engines-native/ppsspp-core"
if ls "$CORE"/*.dylib >/dev/null 2>&1; then
  xattr -dr com.apple.quarantine "$CORE" 2>/dev/null || true
  for f in "$CORE"/*.dylib; do codesign --force -s - "$f"; done
  [ -d "$CORE/system/PPSSPP" ] || echo "prep-engines: WARNING — $CORE/system/PPSSPP is missing (fonts, flash0): games may show no text"
  echo "prep-engines: built-in PPSSPP core ready"
else
  echo "prep-engines: $CORE has no core library, the built-in PSP engine is skipped"
fi
APP="engines-native/ppsspp/PPSSPPSDL.app"
[ -d "$APP" ] || { echo "prep-engines: $APP not found, skipping"; exit 0; }
PLIST="$APP/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :NSPrefersDisplaySafeAreaCompatibilityMode true" "$PLIST" 2>/dev/null \
  || /usr/libexec/PlistBuddy -c "Add :NSPrefersDisplaySafeAreaCompatibilityMode bool true" "$PLIST"
xattr -dr com.apple.quarantine "$APP" 2>/dev/null || true
codesign --force --deep -s - "$APP"
echo "prep-engines: PPSSPP ready (below the camera notch, signed)"
