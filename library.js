// Library: in the browser games live in IndexedDB; in the desktop app (Tauri)
// they are ordinary files in Documents/Emulate Everything (Файлы, Обложки, Сохранения).
const IS_APP = !!(window.__TAURI__ && window.__TAURI__.core);

const EXT_SYS = { nes:'NES', sfc:'SNES', smc:'SNES', n64:'Nintendo 64', z64:'Nintendo 64', v64:'Nintendo 64', gb:'Game Boy', gbc:'Game Boy Color', gba:'GBA',
  md:'Mega Drive', gen:'Mega Drive', smd:'Mega Drive', sms:'Master System', gg:'Game Gear', '32x':'32X', a26:'Atari 2600', exe:'DOS', com:'DOS', cso:'PSP', pbp:'PSP' };
// Anything recorded as a Windows system («Windows», «Windows 95 и новее», «Windows 3.x») goes to the Windows screen
const isWinSys = s => /^Windows/.test(s || '');
const guessSys = n => EXT_SYS[(n.split('.').pop() || '').toLowerCase()] || null;
const cleanTitle = n => n.replace(/\.[^.]+$/, '').replace(/^setup[_ ]+/i, '').replace(/[_.]+/g, ' ').replace(/\s*[\[(][^\])]*[\])]/g, '').trim() || n;

// ---------- browser backend (IndexedDB) ----------
const IDB = (() => {
  let dbp;
  const db = () => dbp || (dbp = new Promise((ok, no) => {
    const r = indexedDB.open('ee-library', 1);
    r.onupgradeneeded = () => r.result.createObjectStore('games', { keyPath: 'id' });
    r.onsuccess = () => ok(r.result); r.onerror = () => no(r.error);
  }));
  const tx = async (mode, fn) => { const d = await db(); return new Promise((ok, no) => {
    const t = d.transaction('games', mode); const s = t.objectStore('games'); let out;
    const q = fn(s); if (q) q.onsuccess = () => out = q.result;
    t.oncomplete = () => ok(out); t.onerror = () => no(t.error); }); };
  return {
    async all() { return (await tx('readonly', s => s.getAll())) || []; },
    async get(id) { return tx('readonly', s => s.get(id)); },
    async put(item) { await tx('readwrite', s => s.put(item)); },
    async addFile(item, file) { item.blob = file; await this.put(item); },
    async patch(it, fields) {
      if ('cover' in fields) it.coverSize = fields.cover ? fields.cover.size : 0;
      if ('state' in fields) it.stateSize = fields.state ? fields.state.byteLength : 0;
      Object.assign(it, fields); await this.put(it);
    },
    async remove(it) { await tx('readwrite', s => s.delete(it.id)); },
    coverURL(g) { return g.cover ? URL.createObjectURL(g.cover) : null; },
  };
})();

// ---------- desktop backend (files on disk via Tauri) ----------
const DISK = (() => {
  const inv = (...a) => window.__TAURI__.core.invoke(...a);
  let root, index = null;
  const safe = s => s.replace(/[\/\\:*?"<>|]+/g, '_').slice(0, 150);
  const url = rel => window.__TAURI__.core.convertFileSrc(root + '/' + rel);
  async function load() {
    if (index) return index;
    root = await inv('lib_root');
    try { index = JSON.parse(await inv('read_text', { rel: 'library.json' })) || {}; } catch (e) { index = {}; }
    // older libraries: folder «Игры» is now «Файлы»; long Windows names («Windows 95 и новее») are just «Windows»
    let fixed = false;
    for (const it of Object.values(index)) {
      if (it.gameFile && it.gameFile.startsWith('Игры/')) { it.gameFile = 'Файлы/' + it.gameFile.slice(5); fixed = true; }
      if (isWinSys(it.sys) && it.sys !== 'Windows') { it.sys = 'Windows'; fixed = true; }
    }
    if (fixed) await save();
    return index;
  }
  const save = () => inv('write_text', { rel: 'library.json', text: JSON.stringify(index, null, 1) });
  const write = (rel, data) => inv('write_bytes', data, { headers: { rel: encodeURIComponent(rel) } });
  const fetchBlob = async rel => { const r = await fetch(url(rel)); if (!r.ok) throw new Error('нет файла ' + rel); return r.blob(); };
  return {
    async all() { return Object.values(await load()); },
    async get(id) {
      const it = (await load())[id]; if (!it) return null;
      const full = Object.assign({}, it);
      full.blob = await fetchBlob(it.gameFile);
      if (it.stateFile) full.state = await (await fetchBlob(it.stateFile)).arrayBuffer();
      return full;
    },
    async put(it) { const m = Object.assign({}, it); delete m.blob; delete m.state; delete m.cover; (await load())[it.id] = m; await save(); },
    async addFile(item, file) {
      const old = (await load())[item.id];
      item.gameFile = old && old.gameFile || 'Файлы/' + safe(item.name);
      if (!old) await write(item.gameFile, new Uint8Array(await file.arrayBuffer()));
      Object.assign(item, { coverFile: old && old.coverFile, stateFile: old && old.stateFile });
      await this.put(item);
    },
    async patch(it, fields) {
      const base = safe(it.name.replace(/\.[^.]+$/, ''));
      if ('cover' in fields) {
        if (it.coverFile) await inv('trash', { rel: it.coverFile });
        it.coverFile = null; it.coverSize = 0;
        if (fields.cover) { it.coverFile = 'Обложки/' + base + '.jpg'; await write(it.coverFile, new Uint8Array(await fields.cover.arrayBuffer())); it.coverSize = fields.cover.size; }
      }
      if ('state' in fields) {
        it.stateFile = null; it.stateSize = 0;
        if (fields.state) { it.stateFile = 'Сохранения/' + base + '.state'; await write(it.stateFile, new Uint8Array(fields.state)); it.stateSize = fields.state.byteLength; }
      }
      const rest = Object.assign({}, fields); delete rest.cover; delete rest.state;
      Object.assign(it, rest); await this.put(it);
    },
    async remove(it) {
      for (const f of [it.gameFile, it.coverFile, it.stateFile, it.win && it.win.bottle]) if (f) { try { await inv('trash', { rel: f }); } catch (e) {} }
      delete (await load())[it.id]; await save();
    },
    coverURL(g) { return g.coverFile ? url(g.coverFile) + '?v=' + (g.coverAt || 0) : null; },
    async reveal(it) { await inv('reveal', { rel: it ? it.gameFile : '' }); },
  };
})();

const STORE = IS_APP ? DISK : IDB;
const LIB = {
  isApp: IS_APP,
  all: () => STORE.all(),
  get: id => STORE.get(id),
  async add(file) {
    try { !IS_APP && navigator.storage && navigator.storage.persist && navigator.storage.persist(); } catch (e) {}
    const id = file.name + '|' + file.size;
    const old = IS_APP ? (await STORE.all()).find(x => x.id === id) : await STORE.get(id);
    const item = Object.assign({}, old || {}, { id, name: file.name, title: old ? old.title : cleanTitle(file.name), size: file.size,
      sys: old ? old.sys : guessSys(file.name), added: old ? old.added : Date.now(), played: Date.now() });
    if (!old || (/\.(iso|bin|img)$/i.test(file.name) && !['PSP', 'PS2'].includes(old.sys))) { const d = await sniffDisc(file); if (d) item.sys = d; }
    await STORE.addFile(item, file); return item;
  },
  async patch(id, fields) { const it = IS_APP ? (await STORE.all()).find(x => x.id === id) : await STORE.get(id); if (!it) return; await STORE.patch(it, fields); return it; },
  async setSys(id, sys) { return this.patch(id, { sys, played: Date.now(), launched: Date.now() }); },
  async remove(id) { const it = (await STORE.all()).find(x => x.id === id); if (it) await STORE.remove(it); },
  async clear() { for (const it of await STORE.all()) await STORE.remove(it); },
  coverURL: g => STORE.coverURL(g),
  reveal: id => IS_APP ? STORE.all().then(a => DISK.reveal(a.find(x => x.id === id))) : null,
};
const coverSize = g => g.coverSize || (g.cover ? g.cover.size : 0);
const stateSize = g => g.stateSize || (g.state ? g.state.byteLength : 0);

function itemSize(g) { return g.size + coverSize(g) + stateSize(g) + (g.win && g.win.size || 0); }
function fmtSize(b) { const u = ['Б','КБ','МБ','ГБ']; let i = 0; while (b >= 1024 && i < 3) { b /= 1024; i++; }
  return (i ? b.toFixed(b < 10 ? 1 : 0) : b).toString().replace('.', ',') + ' ' + u[i]; }
function plural(n, a, b, c) { const m = n % 10, h = n % 100; return m === 1 && h !== 11 ? a : m >= 2 && m <= 4 && (h < 12 || h > 14) ? b : c; }
// Shrinks a picture to 600 px on the long side and stores it as JPEG
async function makeCover(file) {
  const bmp = await createImageBitmap(file); const k = Math.min(1, 600 / Math.max(bmp.width, bmp.height));
  const c = document.createElement('canvas'); c.width = Math.round(bmp.width * k); c.height = Math.round(bmp.height * k);
  c.getContext('2d').drawImage(bmp, 0, 0, c.width, c.height);
  return new Promise(ok => c.toBlob(ok, 'image/jpeg', 0.85));
}
// Native-engine systems (desktop app only)
const NATIVE_ENGINE = { PSP: "ppsspp" };
// Looks at a small piece of a disc image to tell PSP apart (the image is never read whole)
async function sniffDisc(file) {
  if (!/\.(iso|bin|img)$/i.test(file.name) || file.size < 0x8100) return null;
  try { const s = await discSystem(file); return s === 'PSP' || s === 'PS2' || s === 'Windows' ? s : null; } catch (e) { return null; } // only PSP / PS2 are stored from the disc; PS1 keeps the usual path
}

// Reads only the list of files at the end of a zip (central directory) — no unpacking
async function zipEntries(file) {
  const tail = new DataView(await file.slice(Math.max(0, file.size - 66000)).arrayBuffer());
  let eocd = -1;
  for (let i = tail.byteLength - 22; i >= 0; i--) if (tail.getUint32(i, true) === 0x06054b50) { eocd = i; break; }
  if (eocd < 0) return [];
  let count = tail.getUint16(eocd + 10, true), size = tail.getUint32(eocd + 12, true), off = tail.getUint32(eocd + 16, true);
  if (off === 0xffffffff || size === 0xffffffff) { // zip64: locator sits right before the classic record
    const loc = eocd - 20;
    if (loc >= 0 && tail.getUint32(loc, true) === 0x07064b50) {
      const z64 = Number(tail.getBigUint64(loc + 8, true));
      const r = new DataView(await file.slice(z64, z64 + 56).arrayBuffer());
      count = Number(r.getBigUint64(32, true)); size = Number(r.getBigUint64(40, true)); off = Number(r.getBigUint64(48, true));
    }
  }
  const cd = new DataView(await file.slice(off, off + size).arrayBuffer()); const out = []; let p = 0;
  for (let n = 0; n < count && p + 46 <= cd.byteLength; n++) {
    if (cd.getUint32(p, true) !== 0x02014b50) break;
    let usize = cd.getUint32(p + 24, true); const nl = cd.getUint16(p + 28, true), el = cd.getUint16(p + 30, true), cl = cd.getUint16(p + 32, true);
    const name = new TextDecoder().decode(new Uint8Array(cd.buffer, cd.byteOffset + p + 46, nl));
    if (usize === 0xffffffff && el >= 12) usize = Number(cd.getBigUint64(p + 46 + nl + 4, true));
    out.push({ name, size: usize, enc: !!(cd.getUint16(p + 8, true) & 1) }); p += 46 + nl + el + cl;
  }
  return out;
}
// Reads only the file headers of a RAR (v4 and v5) — no unpacking; headers sit in front of each packed file
async function rarEntries(file) {
  const rd = async (off, n) => new Uint8Array(await file.slice(off, Math.min(file.size, off + n)).arrayBuffer());
  const sig = await rd(0, 8), out = [];
  const isRar5 = sig[6] === 1, isRar4 = sig[6] === 0;
  if (!(sig[0] === 0x52 && sig[1] === 0x61 && sig[2] === 0x72 && sig[3] === 0x21) || !(isRar4 || isRar5)) return out;
  let pos = isRar5 ? 8 : 7;
  for (let guard = 0; guard < 200 && pos < file.size; guard++) {
    const b = await rd(pos, 4096); if (b.length < 7) break;
    if (isRar5) {
      let p = 4; const vint = () => { let v = 0, m = 1, c; do { c = b[p++]; v += (c & 0x7f) * m; m *= 128; } while (c & 0x80 && p < b.length); return v; };
      const hsize = vint(), start = p, type = vint(), hflags = vint();
      if (hflags & 1) vint(); const dsize = (hflags & 2) ? vint() : 0;
      if (type === 2) {
        const fflags = vint(), usize = vint(); vint(); if (fflags & 2) p += 4; if (fflags & 4) p += 4; vint(); vint();
        const nl = vint(); out.push({ name: new TextDecoder().decode(b.slice(p, p + nl)), size: usize });
      }
      if (type === 4) { out.push({ name: '', size: 0, enc: true }); break; }
      if (type === 5) break;
      pos += start + hsize + dsize;
    } else {
      const dv = new DataView(b.buffer); const type = b[2], flags = dv.getUint16(3, true), hsize = dv.getUint16(5, true);
      let add = 0;
      if (type === 0x74) {
        let pack = dv.getUint32(7, true), unp = dv.getUint32(11, true); const nl = dv.getUint16(26, true); let np = 32;
        if (flags & 0x100) { pack += dv.getUint32(32, true) * 4294967296; unp += dv.getUint32(36, true) * 4294967296; np = 40; }
        out.push({ name: new TextDecoder().decode(b.slice(np, np + nl)).split('\0')[0], size: unp, enc: !!(flags & 4) }); add = pack;
      } else if (type === 0x73 && (flags & 0x80)) { out.push({ name: '', size: 0, enc: true }); break; }
      else if (flags & 0x8000) add = dv.getUint32(7, true);
      if (type === 0x7b || hsize < 7) break;
      pos += hsize + add;
    }
  }
  return out;
}
const BIG_DISC = 750 * 1024 * 1024; // a PS1 CD holds at most ~700 MB; bigger images are PS2 or PSP
// Reads a disc image like a CD/DVD (ISO 9660), only a few sectors: tells PSP / PS2 / PS1 apart.
// PSP has "PSP GAME" in the volume header; PS2 and PS1 have SYSTEM.CNF with BOOT2 / BOOT.
async function discSystem(file) {
  const head = new Uint8Array(await file.slice(0, 16).arrayBuffer());
  const raw = head[0] === 0 && head[1] === 0xff && head[11] === 0; // raw CD sectors (.bin): 2352 bytes each
  const ss = raw ? 2352 : 2048, off = raw ? (head[15] === 2 ? 24 : 16) : 0;
  const sec = async n => new Uint8Array(await file.slice(n * ss + off, n * ss + off + 2048).arrayBuffer());
  const pvd = await sec(16);
  if (String.fromCharCode(...pvd.slice(1, 6)) !== 'CD001') return null;
  const txt = a => new TextDecoder('latin1').decode(a);
  if (/PSP GAME/.test(txt(pvd.slice(8, 72)))) return 'PSP';
  const dv = new DataView(pvd.buffer), rootLba = dv.getUint32(158, true), rootLen = dv.getUint32(166, true);
  let win = false;
  for (let s = 0; s < Math.min(4, Math.ceil(rootLen / 2048)); s++) {
    const d = await sec(rootLba + s); let p = 0;
    while (p < 2048 && d[p]) {
      const len = d[p], nl = d[p + 32], name = txt(d.slice(p + 33, p + 33 + nl));
      if (/^(AUTORUN\.INF|SETUP\.EXE|INSTALL\.EXE)/i.test(name)) win = true;
      if (/^SYSTEM\.CNF/i.test(name)) {
        const fl = new DataView(d.buffer).getUint32(p + 2, true);
        const cnf = txt(await sec(fl));
        return /BOOT2/i.test(cnf) ? 'PS2' : /BOOT/i.test(cnf) ? 'PS1' : null;
      }
      p += len;
    }
  }
  return win ? 'Windows' : null;
}
// CHD (compressed disc): version-5 header says how big one "unit" is — 2048 means a DVD/UMD, i.e. PS2 or PSP
async function chdIsDvd(file) {
  const h = new DataView(await file.slice(0, 64).arrayBuffer());
  if (new TextDecoder().decode(new Uint8Array(h.buffer, 0, 8)) !== 'MComprHD' || h.getUint32(12) !== 5) return false;
  return h.getUint32(60) === 2048;
}
// Lists any archive libarchive understands (used for small 7z / tar.gz) — small files only
async function listWithLibarchive(file) {
  const { Archive } = await import('./engines/libarchive/libarchive.js');
  Archive.init({ workerUrl: new URL('engines/libarchive/worker-bundle.js', location.href).href });
  const arc = await Archive.open(file);
  const enc = await arc.hasEncryptedData().catch(() => null);
  const list = (await arc.getFilesArray()).map(x => ({ name: (x.path || '') + (x.file && x.file.name || ''), size: x.file && x.file.size || 0, enc: !!enc }));
  return enc && !list.length ? [{ name: '', size: 0, enc: true }] : list;
}
const DISC_RE = /\.(iso|bin|img|chd)$/i;
const verdictFromList = list => {
  if (list.some(x => x.enc)) return { kind: 'password' };
  if (list.some(x => /\.(cso|zso|pbp)$/i.test(x.name) || /(^|[\/\\])PSP_GAME[\/\\]/i.test(x.name))) return { kind: 'heavy', sys: 'PSP', archive: true };
  if (list.some(x => /\.(jso|dax)$/i.test(x.name))) return { kind: 'unsupported', msg: 'В&nbsp;архиве образ PSP в&nbsp;формате JSO или DAX&nbsp;— его движок не&nbsp;открывает. Перепакуйте его в&nbsp;.iso или .cso (например, программой UMDGen) и&nbsp;бросьте снова.' };
  if (list.some(x => /\.ecm$/i.test(x.name))) return { kind: 'unsupported', msg: 'В&nbsp;архиве образ в&nbsp;формате ECM. Сначала раскодируйте его в&nbsp;.bin программой unecm, потом бросьте .bin и&nbsp;.cue.' };
  if (list.some(x => DISC_RE.test(x.name) && x.size > BIG_DISC)) return { kind: 'heavy', sys: 'PS2 или PSP', archive: true };
  // a CD-sized image: PS1, Sega CD … or a PS2 CD. Only the app can tell (it unpacks and looks inside)
  if (list.some(x => /\.(bin|img|iso)$/i.test(x.name) && x.size > 100 * 1024 * 1024)) return { kind: 'cd-archive' };
  if (list.some(x => /\.(dll|msi|cab)$/i.test(x.name))) return { kind: 'windows', archive: true };
  return null;
};
// Looks at a file before it goes to the library. Returns null (ordinary game) or
// { kind: 'heavy', sys, archive } — PSP / PS2, only in the app;
// { kind: 'password' } — archive with a password; { kind: 'unsupported', msg } — format we can't open.
async function inspectFile(file) {
  const ext = (file.name.split('.').pop() || '').toLowerCase();
  if (ext === 'msi') return { kind: 'windows', archive: false };
  if (ext === 'exe') { try { if (await exeIsWindows(file)) return { kind: 'windows', archive: false }; } catch (e) {} return null; }
  if (ext === 'cso' || ext === 'zso' || ext === 'pbp') return { kind: 'heavy', sys: 'PSP', archive: false };
  if (ext === 'jso' || ext === 'dax') return { kind: 'unsupported', msg: 'Это образ PSP в&nbsp;формате ' + ext.toUpperCase() + '&nbsp;— его движок не&nbsp;открывает. Перепакуйте его в&nbsp;.iso или .cso (например, программой UMDGen) и&nbsp;бросьте снова.' };
  if (ext === 'ecm') return { kind: 'unsupported', msg: 'Это образ в&nbsp;формате ECM. Сначала раскодируйте его в&nbsp;.bin программой unecm, потом бросьте .bin и&nbsp;.cue.' };
  if (ext === 'iso' || ext === 'bin' || ext === 'img') {
    let sys = null; try { sys = await discSystem(file); } catch (e) {}
    if (sys === 'PSP' || sys === 'PS2') return { kind: 'heavy', sys, archive: false };
    if (sys === 'Windows') return { kind: 'windows', archive: false, disc: true };
    if (!sys && ext === 'iso' && file.size > BIG_DISC) return { kind: 'heavy', sys: 'PS2 или PSP', archive: false };
    return null;
  }
  if (ext === 'chd') { try { if (await chdIsDvd(file)) return { kind: 'heavy', sys: 'PS2 или PSP', archive: false }; } catch (e) {} return null; }
  if (ext === 'zip' || ext === 'rar') {
    let list = []; try { list = ext === 'zip' ? await zipEntries(file) : await rarEntries(file); } catch (e) {}
    return verdictFromList(list);
  }
  if (ext === '7z' || /\.(tar|tgz|gz|xz|txz|bz2|tbz2|zst)$/i.test(file.name)) {
    if (file.size > 150 * 1024 * 1024) return { kind: 'heavy', sys: 'Большой образ диска', archive: true };
    let list = []; try { list = await listWithLibarchive(file); } catch (e) {}
    return verdictFromList(list);
  }
  return null;
}
// Windows program: the .exe starts with "MZ" and points to a "PE" (Windows 95 and newer) or "NE" (Windows 3.x) header
async function exeIsWindows(file) {
  const b = new Uint8Array(await file.slice(0, 4096).arrayBuffer());
  if (b[0] !== 0x4D || b[1] !== 0x5A) return false;
  let pe = b[0x3C] | b[0x3D] << 8 | b[0x3E] << 16 | b[0x3F] << 24;
  let h = b;
  if (pe + 2 > b.length) { if (pe <= 0 || pe > 1 << 24) return false; h = new Uint8Array(await file.slice(pe, pe + 2).arrayBuffer()); pe = 0; }
  const sig = String.fromCharCode(h[pe], h[pe + 1]);
  return sig === 'PE' || sig === 'NE';
}
// kept for older callers
async function heavyKind(file) { const r = await inspectFile(file); return r && r.kind === 'heavy' ? r : null; }
