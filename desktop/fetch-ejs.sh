#!/bin/bash
# Downloads EmulatorJS (GPL-3.0) and the cores for our systems from npm
# into ../engines/ejs — the website and the desktop app use this one copy (no outside server). Run once: bash fetch-ejs.sh
set -e
cd "$(dirname "$0")"; V=4.2.3; E=../engines/ejs
CORES="fceumm snes9x mupen64plus_next gambatte mgba genesis_plus_gx picodrive pcsx_rearmed stella2014 prosystem gearcoleco handy mednafen_ngp mednafen_pce mednafen_wswan"
T=$(mktemp -d); cd "$T"
npm pack @emulatorjs/emulatorjs@$V --silent >/dev/null
for c in $CORES; do npm pack @emulatorjs/core-$c@$V --silent >/dev/null || echo "нет ядра $c"; done
cd - >/dev/null; rm -rf $E 2>/dev/null || true; mkdir -p $E/cores/reports
tar xzf "$T"/emulatorjs-emulatorjs-$V.tgz -C "$T" && cp -r "$T"/package/data/. $E/ && cp "$T"/package/LICENSE $E/LICENSE
for f in "$T"/emulatorjs-core-*.tgz; do d=$(mktemp -d); tar xzf "$f" -C "$d"
  for w in "$d"/package/*-wasm.data; do case "$w" in *-thread-*) ;; *) cp "$w" $E/cores/;; esac; done
  cp "$d"/package/reports/*.json $E/cores/reports/ 2>/dev/null || true; rm -rf "$d"; done
# the npm package has no minified bundle; glue the sources together in the same order loader.js uses
for f in emulator nipplejs shaders storage gamepad GameManager socket.io.min compression; do cat "$E/src/$f.js"; echo ";"; done > $E/emulator.min.js
cp $E/emulator.css $E/emulator.min.css
rm -rf "$T"; du -sh $E; ls $E/cores | wc -l
