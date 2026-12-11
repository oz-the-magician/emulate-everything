#!/bin/bash
# Prepares the bundled native engines before the app is built (runs on the Mac).
# PPSSPP: draw below the camera notch on MacBooks that have one (otherwise the top of the
# pause menu disappears under it), then re-sign the engine so macOS still lets it start.
set -e
cd "$(dirname "$0")"
# 7-Zip 25.01 (Igor Pavlov, LGPL + unRAR restriction): unpacks every kind of RAR (solid, with filters) and 7z
# that the system's own `tar` can't. Downloaded once from the author's GitHub page, checked against a fixed
# checksum, put into engines-native/7zip (the app gets it as Resources/engines/7zip/7zz).
SZ_URL="https://github.com/ip7z/7zip/releases/download/25.01/7z2501-mac.tar.xz"
SZ_SUM="26aa75bc262bb10bf0805617b95569c3035c2c590a99f7db55c7e9607b2685e0"
if [ ! -x engines-native/7zip/7zz ]; then
  mkdir -p engines-native/7zip
  TMP="$(mktemp -d)"
  if curl -fsSL -o "$TMP/7z.tar.xz" "$SZ_URL" && [ "$(shasum -a 256 "$TMP/7z.tar.xz" | cut -d' ' -f1)" = "$SZ_SUM" ]; then
    tar -xJf "$TMP/7z.tar.xz" -C engines-native/7zip 7zz License.txt
    chmod +x engines-native/7zip/7zz
    echo "prep-engines: 7-Zip ready"
  else
    echo "prep-engines: WARNING — 7-Zip not downloaded (no internet or wrong checksum): RAR archives open the old way"
  fi
  rm -rf "$TMP"
fi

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
