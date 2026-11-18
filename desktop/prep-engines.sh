#!/bin/bash
# Prepares the bundled native engines before the app is built (runs on the Mac).
# PPSSPP: draw below the camera notch on MacBooks that have one (otherwise the top of the
# pause menu disappears under it), then re-sign the engine so macOS still lets it start.
set -e
cd "$(dirname "$0")"
# Built-in engines ("path B"): engines-native/<engine>-core (ppsspp, play, pcee2 …).
# Files downloaded from the internet are blocked by macOS until the quarantine mark is removed
# and the library is signed for this computer.
for CORE in engines-native/*-core; do
  [ -d "$CORE" ] || continue
  NAME="$(basename "$CORE" -core)"
  if ls "$CORE"/*.dylib >/dev/null 2>&1; then
    xattr -dr com.apple.quarantine "$CORE" 2>/dev/null || true
    for f in "$CORE"/*.dylib; do codesign --force -s - "$f"; done
    mkdir -p "$CORE/system"
    case "$NAME" in
      ppsspp) [ -d "$CORE/system/PPSSPP" ] || echo "prep-engines: WARNING — $CORE/system/PPSSPP is missing (fonts, flash0): games may show no text" ;;
      pcee2) ls "$CORE"/system/pcsx2/bios/*.bin >/dev/null 2>&1 || echo "prep-engines: WARNING — no PS2 BIOS (.bin) in $CORE/system/pcsx2/bios: PCEE2 will not start games" ;;
    esac
    echo "prep-engines: built-in $NAME core ready"
  else
    echo "prep-engines: $CORE has no core library, the built-in $NAME engine is skipped"
  fi
done
APP="engines-native/ppsspp/PPSSPPSDL.app"
[ -d "$APP" ] || { echo "prep-engines: $APP not found, skipping"; exit 0; }
PLIST="$APP/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :NSPrefersDisplaySafeAreaCompatibilityMode true" "$PLIST" 2>/dev/null \
  || /usr/libexec/PlistBuddy -c "Add :NSPrefersDisplaySafeAreaCompatibilityMode bool true" "$PLIST"
xattr -dr com.apple.quarantine "$APP" 2>/dev/null || true
codesign --force --deep -s - "$APP"
echo "prep-engines: PPSSPP ready (below the camera notch, signed)"
