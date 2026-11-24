#!/bin/bash
# Puts Wine (Windows programs) into the built app — after `tauri build`, because Tauri's own resource
# copying doesn't keep Wine's internal links. Runs on the Mac.
#   engines-wine/src/wine-devel-…-osx64.tar.xz — Wine from Gcenx (macOS_Wine_builds)
#   engines-wine/src/dxmt-…-builtin.tar.gz      — DXMT (DirectX 10/11 → Metal)
#   engines-wine/src/winemac-dxmt-wine-….zip     — our winemac.so: Wine's Mac window driver built from the same
#                                                  Wine version + one patch that gives DXMT the functions it needs
#                                                  (github.com/oz-the-magician/wine-dxmt-build). With it DXMT is on.
# Both are unpacked here, on the Mac, with the Mac's own tar: the archives hold links and file flags
# that other unpackers get wrong (files came out unreadable).
set -e
cd "$(dirname "$0")"
APP="src-tauri/target/release/bundle/macos/Emulate Everything.app"
[ -d "$APP" ] || { echo "pack-wine: $APP not found"; exit 1; }
W=engines-wine
WSRC="$(ls "$W"/src/wine-*-osx64.tar.xz 2>/dev/null | tail -1)"
DSRC="$(ls "$W"/src/dxmt-*.tar.gz 2>/dev/null | tail -1)"
MSRC="$(ls "$W"/src/winemac-dxmt-*.zip 2>/dev/null | tail -1)"
if [ ! -f "$W/runtime/.unpacked-on-mac" ]; then
  [ -n "$WSRC" ] || { echo "pack-wine: no Wine archive in $W/src — the app is built without Windows programs"; exit 0; }
  echo "pack-wine: unpacking $(basename "$WSRC") …"
  rm -rf "$W/runtime" "$W/_x"; mkdir -p "$W/_x"
  tar -xJf "$WSRC" -C "$W/_x"
  mv "$W"/_x/*.app/Contents/Resources/wine "$W/runtime"
  rm -rf "$W/_x"
  touch "$W/runtime/.unpacked-on-mac"
fi
if [ -n "$DSRC" ] && [ ! -f "$W/dxmt/.unpacked-on-mac" ]; then
  rm -rf "$W/dxmt" "$W/_d"; mkdir -p "$W/_d"
  tar -xzf "$DSRC" -C "$W/_d"
  mv "$W"/_d/*/ "$W/dxmt"; rm -rf "$W/_d"
  touch "$W/dxmt/.unpacked-on-mac"
fi
DEST="$APP/Contents/Resources/engines/wine"
mkdir -p "$DEST"
rsync -a --delete --exclude .unpacked-on-mac "$W/runtime/" "$DEST/runtime/"
DX="no DXMT"
if [ -d "$W/dxmt" ]; then
  rsync -a --delete --exclude .unpacked-on-mac "$W/dxmt/" "$DEST/dxmt/"
  LW="$DEST/runtime/lib/wine"
  cp "$W/dxmt/x86_64-unix/winemetal.so" "$LW/x86_64-unix/"
  cp "$W/dxmt/x86_64-windows/winemetal.dll" "$LW/x86_64-windows/"
  cp "$W/dxmt/i386-windows/winemetal.dll" "$LW/i386-windows/"
  if [ -n "$MSRC" ]; then
    # DXMT on: our window driver (it exports macdrv_functions, which DXMT needs to draw into a window) replaces
    # Wine's, and DXMT's DirectX 10/11 files take the place of Wine's own — they are "builtin" files, so they must
    # sit right here (copies inside a bottle are ignored). Only inside the app: engines-wine/runtime stays as it was.
    rm -rf "$W/_m"; mkdir -p "$W/_m"
    unzip -q -o "$MSRC" winemac.so -d "$W/_m"
    cp "$W/_m/winemac.so" "$LW/x86_64-unix/winemac.so"; rm -rf "$W/_m"
    for a in x86_64-windows i386-windows; do
      for f in d3d11.dll dxgi.dll d3d10core.dll; do cp "$W/dxmt/$a/$f" "$LW/$a/"; done
    done
    touch "$DEST/runtime/.dxmt-active"
    DX="DXMT active ($(basename "$MSRC"))"
  else
    # without our window driver DXMT can't create its Metal view ("Failed to create metal view"): Wine's own DirectX stays
    DX="DXMT bundled, not active (no engines-wine/src/winemac-dxmt-*.zip)"
  fi
fi
# helper programs that run inside Wine (innoextract.exe — unpacks installers without running them)
if [ -d "$W/tools" ]; then rsync -a --delete "$W/tools/" "$DEST/tools/"; else echo "pack-wine: no $W/tools (innoextract.exe) — crashed installers can't be unpacked"; fi
xattr -dr com.apple.quarantine "$DEST" 2>/dev/null || true
# the bundle changed after the build: seal it again (ad-hoc, for this computer)
codesign --force -s - "$APP"
echo "pack-wine: Wine ($(basename "$WSRC")) ready in the app — $DX"
