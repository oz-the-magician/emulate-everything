// Tricky test files, made on the fly: tiny fakes with the right "signatures", no real games or BIOS.
// Each one says what the app should decide about it:
//   lib    — what the library decides when the file is added (index.html: inspectFile + «not a game» check)
//   player — which console the browser player recognises (player.html: handle); null = not checked there
import { deflateRawSync } from 'node:zlib';
import { readFileSync } from 'node:fs';

const enc = new TextEncoder();
// checksum for zip entries (own copy: older Node.js has no zlib.crc32)
let CRC_T;
function crc32(b) {
  if (!CRC_T) { CRC_T = new Uint32Array(256); for (let n = 0; n < 256; n++) { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xEDB88320 ^ (c >>> 1) : c >>> 1; CRC_T[n] = c >>> 0; } }
  let c = 0xFFFFFFFF; for (let i = 0; i < b.length; i++) c = CRC_T[(c ^ b[i]) & 0xFF] ^ (c >>> 8); return (c ^ 0xFFFFFFFF) >>> 0;
}
const bytes = n => new Uint8Array(n);
const put = (b, off, str) => { b.set(enc.encode(str), off); return b; };

// ---- tiny zip writer (stored or deflated; «encrypted» flag only marks the entry, the data is junk)
export function makeZip(entries) {
  const parts = [], cd = []; let off = 0;
  for (const e of entries) {
    const name = enc.encode(e.name), raw = e.data || bytes(0);
    const data = e.deflate ? new Uint8Array(deflateRawSync(raw)) : raw;
    const crc = crc32(raw) >>> 0, flags = (e.enc ? 1 : 0) | 0x800, method = e.deflate ? 8 : 0;
    const lh = new DataView(new ArrayBuffer(30));
    lh.setUint32(0, 0x04034b50, true); lh.setUint16(4, 20, true); lh.setUint16(6, flags, true); lh.setUint16(8, method, true);
    lh.setUint32(14, crc, true); lh.setUint32(18, data.length, true); lh.setUint32(22, raw.length, true); lh.setUint16(26, name.length, true);
    const ch = new DataView(new ArrayBuffer(46));
    ch.setUint32(0, 0x02014b50, true); ch.setUint16(4, 20, true); ch.setUint16(6, 20, true); ch.setUint16(8, flags, true); ch.setUint16(10, method, true);
    ch.setUint32(16, crc, true); ch.setUint32(20, data.length, true); ch.setUint32(24, raw.length, true); ch.setUint16(28, name.length, true); ch.setUint32(42, off, true);
    parts.push(new Uint8Array(lh.buffer), name, data); cd.push(new Uint8Array(ch.buffer), name);
    off += 30 + name.length + data.length;
  }
  const cdSize = cd.reduce((a, b) => a + b.length, 0);
  const end = new DataView(new ArrayBuffer(22));
  end.setUint32(0, 0x06054b50, true); end.setUint16(8, entries.length, true); end.setUint16(10, entries.length, true);
  end.setUint32(12, cdSize, true); end.setUint32(16, off, true);
  return concat([...parts, ...cd, new Uint8Array(end.buffer)]);
}
const concat = arr => { const out = bytes(arr.reduce((a, b) => a + b.length, 0)); let o = 0; for (const a of arr) { out.set(a, o); o += a.length; } return out; };

// ---- cartridges: just the header each console is recognised by
const nes = () => { const b = bytes(16 + 16384 + 8192); b.set([0x4E, 0x45, 0x53, 0x1A, 1, 1], 0); return b; };
const snes = () => { const b = bytes(0x8000); put(b, 0x7FC0, 'TEST GAME SNES       '); b[0x7FDC] = 0xCB; b[0x7FDD] = 0xED; b[0x7FDE] = 0x34; b[0x7FDF] = 0x12; return b; };
const gb = () => { const b = bytes(0x8000); b.set([0xCE, 0xED, 0x66, 0x66], 0x104); put(b, 0x134, 'TESTGAME'); return b; };
const gba = () => { const b = bytes(0x400); put(b, 0xA0, 'TESTGAME'); b[0xB2] = 0x96; return b; };
const md = () => { const b = bytes(0x400); put(b, 0x100, 'SEGA MEGA DRIVE '); put(b, 0x150, 'TEST GAME'); return b; };
const n64 = () => { const b = bytes(0x1000); b.set([0x80, 0x37, 0x12, 0x40], 0); put(b, 0x20, 'TEST GAME'); return b; };
const segacd = () => { const b = bytes(0x1000); put(b, 0, 'SEGADISCSYSTEM  '); return b; };

// ---- programs: «MZ» + where the next header is; PE = Windows 95+, NE = Windows 3.x, nothing = DOS
const exe = kind => { const b = bytes(1024); b[0] = 0x4D; b[1] = 0x5A; if (kind !== 'dos') { b[0x3C] = 0x80; put(b, 0x80, kind === 'ne' ? 'NE' : 'PE\0\0'); } return b; };

// ---- disc images (ISO 9660): label sector 16, root folder sector 18, SYSTEM.CNF sector 19
function iso({ systemId = '', cnf = null, files = [] }) {
  const S = 2048, b = bytes(S * 22);
  const pvd = 16 * S; b[pvd] = 1; put(b, pvd + 1, 'CD001'); b[pvd + 6] = 1; put(b, pvd + 8, systemId.padEnd(32)); put(b, pvd + 40, 'TEST'.padEnd(32));
  const dv = new DataView(b.buffer);
  b[pvd + 156] = 34; dv.setUint32(pvd + 158, 18, true); dv.setUint32(pvd + 166, S, true); b[pvd + 188] = 1;
  let p = 18 * S;
  const rec = (name, lba, len) => { const n = enc.encode(name); const l = 33 + n.length + (n.length % 2 ? 0 : 1);
    b[p] = l; dv.setUint32(p + 2, lba, true); dv.setUint32(p + 10, len, true); b[p + 32] = n.length; b.set(n, p + 33); p += l; };
  rec('\0', 18, S); rec('\x01', 18, S);
  if (cnf) { rec('SYSTEM.CNF;1', 19, cnf.length); put(b, 19 * S, cnf); }
  for (const f of files) rec(f, 20, 4);
  return b;
}

const fixedSevenZip = () => new Uint8Array(readFileSync(new URL('./fixtures/nes-in-7z-named.zip', import.meta.url)));

// what: shown in the report; name: the file name the app sees
export function fixtures() {
  return [
    { what: 'Ром NES', name: 'Test Game (USA).nes', data: nes(), lib: 'обычный', player: 'nes' },
    { what: 'Ром NES с окончанием .bin', name: 'Test Game.bin', data: nes(), lib: 'обычный', player: 'nes' },
    { what: 'Ром NES без окончания', name: 'Test Game', data: nes(), lib: 'обычный', player: 'nes' },
    { what: 'Ром SNES', name: 'Test Game.sfc', data: snes(), lib: 'обычный', player: 'snes' },
    { what: 'Ром SNES с чужим окончанием .gba', name: 'Test Game.gba', data: snes(), lib: 'обычный', player: 'snes' },
    { what: 'Ром Game Boy', name: 'Test Game.gb', data: gb(), lib: 'обычный', player: 'gb' },
    { what: 'Ром Game Boy Advance', name: 'Test Game.gba', data: gba(), lib: 'обычный', player: 'gba' },
    { what: 'Ром Mega Drive', name: 'Test Game.md', data: md(), lib: 'обычный', player: 'md' },
    { what: 'Ром Mega Drive с окончанием .bin', name: 'Test Game (Sega).bin', data: md(), lib: 'обычный', player: 'md' },
    { what: 'Ром Nintendo 64', name: 'Test Game.z64', data: n64(), lib: 'обычный', player: 'n64' },
    { what: 'Диск Sega CD (.bin)', name: 'Test Disc.bin', data: segacd(), lib: 'обычный', player: 'segacd' },
    { what: 'Диск PlayStation (.iso)', name: 'Test Disc PS1.iso', data: iso({ systemId: 'PLAYSTATION', cnf: 'BOOT = cdrom:\\SLUS_000.01;1\r\n' }), lib: 'обычный', player: 'psx' },
    { what: 'Диск PS2 (.iso)', name: 'Test Disc PS2.iso', data: iso({ systemId: 'PLAYSTATION', cnf: 'BOOT2 = cdrom0:\\SLUS_200.00;1\r\nVER = 1.00\r\n' }), lib: 'только в приложении: PS2', player: null },
    { what: 'Диск PSP (.iso)', name: 'Test Disc PSP.iso', data: iso({ systemId: 'PSP GAME' }), lib: 'только в приложении: PSP', player: null },
    { what: 'Диск Windows (.iso с autorun)', name: 'Test Disc PC.iso', data: iso({ files: ['AUTORUN.INF;1', 'SETUP.EXE;1'] }), lib: 'Windows', player: null },
    { what: 'Образ PSP .cso', name: 'Test Game.cso', data: put(bytes(64), 0, 'CISO'), lib: 'только в приложении: PSP', player: null },
    { what: 'Образ PSP .jso', name: 'Test Game.jso', data: bytes(64), lib: 'не открывается', player: null },
    { what: 'Программа Windows (.exe)', name: 'Program.exe', data: exe('pe'), lib: 'Windows', player: 'win32' },
    { what: 'Программа Windows 3.x (.exe)', name: 'Old Program.exe', data: exe('ne'), lib: 'Windows', player: 'win16' },
    { what: 'Программа DOS (.exe)', name: 'GAME.EXE', data: exe('dos'), lib: 'обычный', player: 'dos' },
    { what: 'zip с ромом NES', name: 'Test Game (zip).zip', data: makeZip([{ name: 'Test Game.nes', data: nes(), deflate: true }]), lib: 'обычный', player: 'nes' },
    { what: 'zip с двумя ромами', name: 'Two Games.zip', data: makeZip([{ name: 'A.nes', data: nes() }, { name: 'B.gb', data: gb() }]), lib: 'обычный', player: 'выбор из 2' },
    { what: '7z, переименованный в .zip (ром NES внутри)', name: 'Renamed 7z.zip', data: fixedSevenZip(), lib: 'обычный', player: 'nes' },
    { what: 'zip с игрой DOS', name: 'DOS Game.zip', data: makeZip([{ name: 'GAME/GAME.EXE', data: exe('dos') }, { name: 'GAME/DATA.DAT', data: bytes(100) }]), lib: 'обычный', player: 'dos' },
    { what: 'zip с программой Windows и .dll', name: 'Win Program.zip', data: makeZip([{ name: 'Prog/prog.exe', data: exe('pe') }, { name: 'Prog/helper.dll', data: exe('pe') }]), lib: 'Windows (архив)', player: null },
    { what: 'zip с одной программой Windows без .dll (сжатый)', name: 'Win Game.zip', data: makeZip([{ name: 'Game/game.exe', data: exe('pe'), deflate: true }, { name: 'Game/data.pak', data: bytes(200) }]), lib: 'Windows (архив)', player: null },
    { what: 'Программа для Mac (.app в zip)', name: 'Mac Program.zip', data: makeZip([{ name: 'Test.app/Contents/Info.plist', data: enc.encode('<plist/>') }, { name: 'Test.app/Contents/MacOS/Test', data: bytes(64) }]), lib: 'Mac', player: null },
    { what: 'Обёртка Wine для Mac (.app с .exe внутри)', name: 'Wrapper.zip', data: makeZip([{ name: 'Game.app/Contents/Info.plist', data: enc.encode('<plist/>') }, { name: 'Game.app/Contents/SharedSupport/drive_c/Game/game.exe', data: exe('pe') }]), lib: 'Windows (обёртка)', player: null },
    { what: 'zip с образом PSP .cso', name: 'PSP in zip.zip', data: makeZip([{ name: 'game.cso', data: put(bytes(64), 0, 'CISO') }]), lib: 'только в приложении: PSP', player: null },
    { what: 'zip с паролем', name: 'Locked.zip', data: makeZip([{ name: 'game.nes', data: nes(), enc: true }]), lib: 'с паролем', player: null },
    { what: 'Картинка .png', name: 'cover.png', data: bytes(64), lib: 'не игра', player: null },
    { what: 'Документ .pdf', name: 'manual.pdf', data: put(bytes(64), 0, '%PDF-1.4'), lib: 'не игра', player: null },
  ];
}
