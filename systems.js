// One table: which system runs where and by which engine. Every page and library.js take their lists from here,
// so a new system or engine is added in this one place.
//
//   id     — short key (the console player's own name for it)
//   name   — the name stored in the library and shown to people
//   page   — engine inside the page: 'ejs' (EmulatorJS core `core`), 'jsdos' (DOS), 'none' (recognised, runs elsewhere)
//   ext    — file extensions the console player recognises
//   pad    — keyboard / gamepad layout kind (tables in library.js, PADCTL)
//   run    — where it runs: web = browser, mac = Mac app, win = Windows app; the value says how:
//            'page' (engine inside the page), 'core' (built-in engine `engines`, the first one is used by «Запустить»),
//            'wine' (Windows programs on the Mac), 'host' (the computer runs it itself)
//   icon   — system icon (icons.js, «sys-<icon>»)      chip — short label for the home screen (none: not listed there)
//   label  — name on «Что работает» when it differs     files — the files it takes, as said on «Что работает»
//   note   — side note on «Что работает»; bios — needs the person's own BIOS      alias — other library names, same icon
//   gp     — gamepad changes against GP_BASE (below): standard button → console button
//   match  — for systems the app recognises on its own: which library names belong to this row (default: exactly `name`)
const SYSTEM_TABLE = [
  { id: 'nes',    name: 'NES / Dendy',        page: 'ejs', core: 'nes',       ext: 'nes fds',     pad: 'two',  icon: 'nes', chip: 'NES', files: '.nes, .fds', run: { web: 'page', mac: 'page', win: 'page' } },
  { id: 'snes',   name: 'Super Nintendo',     page: 'ejs', core: 'snes',      ext: 'sfc smc',     pad: 'snes', icon: 'snes', chip: 'SNES', files: '.sfc, .smc', run: { web: 'page', mac: 'page', win: 'page' } },
  { id: 'n64',    name: 'Nintendo 64',        page: 'ejs', core: 'n64',       ext: 'n64 z64 v64', pad: 'n64',  gp: { 7: 12 }, icon: 'n64', chip: 'Nintendo 64', files: '.n64, .z64, .v64', run: { web: 'page', mac: 'page', win: 'page' } },
  { id: 'gb',     name: 'Game Boy / Color',   page: 'ejs', core: 'gb',        ext: 'gb gbc',      pad: 'two',  icon: 'gb', chip: 'Game Boy', files: '.gb, .gbc', run: { web: 'page', mac: 'page', win: 'page' } },
  { id: 'gba',    name: 'Game Boy Advance',   page: 'ejs', core: 'gba',       ext: 'gba',         pad: 'gba',  icon: 'gba', chip: 'GBA', files: '.gba', run: { web: 'page', mac: 'page', win: 'page' } },
  { id: 'md',     name: 'Sega Mega Drive',    page: 'ejs', core: 'segaMD',    ext: 'md gen smd',  pad: 'md',   icon: 'md', chip: 'Mega Drive', files: '.md, .gen, .smd, .bin', run: { web: 'page', mac: 'page', win: 'page' } },
  { id: 'sms',    name: 'Sega Master System', page: 'ejs', core: 'segaMS',    ext: 'sms',         pad: 'sms',  icon: 'sms', chip: 'Master System', files: '.sms', run: { web: 'page', mac: 'page', win: 'page' } },
  { id: 'gg',     name: 'Sega Game Gear',     page: 'ejs', core: 'segaGG',    ext: 'gg',          pad: 'two',  icon: 'gg', chip: 'Game Gear', files: '.gg', run: { web: 'page', mac: 'page', win: 'page' } },
  { id: 's32x',   name: 'Sega 32X',           page: 'ejs', core: 'sega32x',   ext: '32x',         pad: 'md',   icon: 's32x', chip: '32X', files: '.32x', run: { web: 'page', mac: 'page', win: 'page' } },
  { id: 'segacd', name: 'Sega CD',            page: 'ejs', core: 'segaCD',    ext: '', bios: 'segacd', pad: 'md', icon: 'segacd', chip: 'Sega CD', files: '.cue + .bin, .chd', run: { web: 'page', mac: 'page', win: 'page' } },
  { id: 'psx',    name: 'PlayStation',        page: 'ejs', core: 'psx',       ext: 'cue chd pbp', pad: 'psx',  icon: 'psx', chip: 'PlayStation', files: '.cue + .bin, .chd, .pbp', note: 'BIOS не&nbsp;обязателен', run: { web: 'page', mac: 'page', win: 'page' } },
  { id: 'a2600',  name: 'Atari 2600',         page: 'ejs', core: 'atari2600', ext: 'a26',         pad: 'two',  icon: 'a2600', chip: 'Atari 2600', files: '.a26', run: { web: 'page', mac: 'page', win: 'page' } },
  { id: 'a7800',  name: 'Atari 7800',         page: 'ejs', core: 'atari7800', ext: 'a78',         pad: 'two',  icon: 'a7800', files: '.a78', run: { web: 'page', mac: 'page', win: 'page' } },
  { id: 'lynx',   name: 'Atari Lynx',         page: 'ejs', core: 'lynx',      ext: 'lnx', bios: 'lynx', pad: 'two', icon: 'lynx', files: '.lnx', run: { web: 'page', mac: 'page', win: 'page' } },
  { id: 'pce',    name: 'PC Engine',          page: 'ejs', core: 'pce',       ext: 'pce',         pad: 'two',  icon: 'pce', files: '.pce', run: { web: 'page', mac: 'page', win: 'page' } },
  { id: 'ngp',    name: 'Neo Geo Pocket',     page: 'ejs', core: 'ngp',       ext: 'ngp ngc',     pad: 'two',  icon: 'ngp', files: '.ngp, .ngc', run: { web: 'page', mac: 'page', win: 'page' } },
  { id: 'ws',     name: 'WonderSwan',         page: 'ejs', core: 'ws',        ext: 'ws wsc',      pad: 'two',  icon: 'ws', files: '.ws, .wsc', run: { web: 'page', mac: 'page', win: 'page' } },
  { id: 'coleco', name: 'ColecoVision',       page: 'ejs', core: 'coleco',    ext: 'col', bios: 'coleco', pad: 'two', icon: 'coleco', files: '.col', run: { web: 'page', mac: 'page', win: 'page' } },
  { id: 'dos',    name: 'DOS',                page: 'jsdos',                  ext: 'exe com bat',              icon: 'dos', chip: 'DOS', files: '.exe, .com, .bat или&nbsp;архив с&nbsp;программой', run: { web: 'page', mac: 'page', win: 'page' } },
  // the console player only recognises these; the library keeps them as «Windows» (row below)
  { id: 'win16',  name: 'Windows 3.x',        page: 'none', lib: 'Windows', ext: '', run: {} },
  { id: 'win32',  name: 'Windows 95 и новее', page: 'none', lib: 'Windows', ext: '', run: {} },
  // the app's own systems (not in the browser)
  { id: 'psp',     name: 'PSP',     icon: 'psp', chip: 'PSP', files: '.iso, .cso, .pbp', native: 'ppsspp', engines: [['ppsspp', 'PPSSPP']], run: { mac: 'core' } },
  { id: 'ps2',     name: 'PS2',     label: 'PlayStation 2', icon: 'ps2', chip: 'PlayStation 2', files: 'образ диска .iso, .chd', bios: 'ps2', alias: ['PS2 или PSP', 'Большой образ диска'], match: /PS2|Большой образ/, engines: [['pcee2', 'PCEE2'], ['play', 'Play!']], run: { mac: 'core' } },
  { id: 'windows', name: 'Windows', label: 'Программы и&nbsp;игры для&nbsp;Windows', icon: 'win', chip: 'Игры и программы для Windows', files: '.exe, установщики, архивы', note: 'через Wine, DirectX до&nbsp;11', noteWin: 'прямо в&nbsp;Windows; программы Windows 3.1, другой язык и&nbsp;старое 3D&nbsp;— через помощники', match: /^Windows/, run: { mac: 'wine', win: 'host' } },
  { id: 'mac',     name: 'Mac',     label: 'Программы для&nbsp;Mac', icon: 'mac', files: '.app в&nbsp;архиве zip', run: { mac: 'host' } },
];

// Gamepad, by position — like each console's own pad: the bottom button is B on Nintendo, × on PlayStation, B on Mega Drive.
// Standard buttons: 0 bottom, 1 right, 2 left, 3 top, 4 L1, 5 R1, 6 L2, 7 R2, 8 Select, 9 Start, 10 L3, 11 R3, 12–15 D-pad ↑ ↓ ← →.
// Console buttons are the browser engine's numbers: 0 B, 8 A, 1 Y, 9 X, 10 L, 11 R, 12 L2, 13 R2, 2 Select, 3 Start, 14 L3, 15 R3, 4–7 D-pad.
// (Mega Drive: Y·B·A are its A·B·C, L·X·R its X·Y·Z; N64: B is A, Y is B, L2 is Z.)
const GP_BASE = [0, 8, 1, 9, 10, 11, 12, 13, 2, 3, 14, 15, 4, 5, 6, 7];
// built-in engines (PSP, PS2): their action → standard button (core-player.html reads the pad the same way)
const GP_CORE = { x: 0, o: 1, sq: 2, tr: 3, l1: 4, r1: 5, l2: 6, r2: 7, select: 8, start: 9, l3: 10, r3: 11 };

const SYS = (() => {
  const T = SYSTEM_TABLE;
  const pageRows = T.filter(r => r.page);
  const appRows = T.filter(r => !r.page);
  // the console player: id → { name, engine, core, bios } and extension → id
  const PLAYER = {}, EXT = {};
  for (const r of pageRows) {
    PLAYER[r.id] = Object.assign({ name: r.name, engine: r.page }, r.core ? { core: r.core } : {}, r.bios ? { bios: r.bios } : {});
    for (const e of (r.ext || '').split(' ').filter(Boolean)) EXT[e] = r.id;
  }
  // library name → layout kind
  const PAD = {}; for (const r of T) if (r.pad) PAD[r.name] = r.pad;
  // built-in engines and separate programs, by library name
  const ENGINES = {}, NATIVE = {};
  for (const r of T) { if (r.engines) ENGINES[r.name] = r.engines; if (r.native) NATIVE[r.name] = r.native; }
  // which of the app's own systems a library name belongs to (Windows, PSP, PS2, Mac) — or none (consoles, DOS)
  const appRow = name => appRows.find(r => r.match ? r.match.test(name || '') : r.name === name) || null;
  // the computer the app runs on: 'mac' / 'win' (in the browser: 'web')
  const here = () => typeof window === 'undefined' || !(window.__TAURI__ && window.__TAURI__.core) ? 'web'
    : /Win/i.test(navigator.platform || navigator.userAgent) ? 'win' : 'mac';
  // how a row runs on this computer ('page', 'core', 'wine', 'host') or null — not here
  const how = (row, where = here()) => (row && row.run && row.run[where]) || null;
  // library name → icon (name, label and aliases)
  const ICON = {}; for (const r of T) if (r.icon) for (const n of [r.name, r.label, ...(r.alias || [])]) if (n) ICON[n] = r.icon;
  ICON['PlayStation 1'] = 'psx';
  // home-screen chips: browser systems, then the app's own
  const chips = app => T.filter(r => r.chip && (app ? !r.page : r.page)).map(r => r.chip);
  // gamepad map for a layout kind ('md', 'n64' …): standard button → console button
  const gp = kind => { const m = GP_BASE.slice(), r = T.find(x => x.pad === kind && x.gp); if (r) for (const [s, a] of Object.entries(r.gp)) m[s] = a; return m; };
  return { TABLE: T, PLAYER, EXT, PAD, ENGINES, NATIVE, ICON, chips, gp, appRow, here, how };
})();
