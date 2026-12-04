// Library: in the browser games live in IndexedDB; in the desktop app (Tauri)
// they are ordinary files in Documents/Emulate Everything (Файлы, Обложки, Сохранения).
const IS_APP = !!(window.__TAURI__ && window.__TAURI__.core);
// The one place for the version shown to people (header, «Что работает», problem reports). Keep in step with desktop/src-tauri/tauri.conf.json
const APP_VERSION = '0.1';

// On adding, the system is guessed from the extension and written with the table's full name (systems.js), so the keys
// and the icon are there right away. Disc images and .bat are left to the player (cue/chd: PS1 or Sega CD; pbp: PSP here).
const EXT_SYS = (() => {
  const m = {};
  for (const [e, id] of Object.entries(SYS.EXT)) if (!['cue', 'chd', 'pbp', 'bat'].includes(e)) m[e] = SYS.PLAYER[id].name;
  return Object.assign(m, { exe: 'DOS', com: 'DOS', cso: 'PSP', pbp: 'PSP' });
})();
// older versions wrote short names on adding («NES», «Mega Drive») — read them as the table's names
const OLD_SYS = { 'NES': 'NES / Dendy', 'SNES': 'Super Nintendo', 'Game Boy': 'Game Boy / Color', 'Game Boy Color': 'Game Boy / Color',
  'GBA': 'Game Boy Advance', 'Mega Drive': 'Sega Mega Drive', 'Master System': 'Sega Master System', 'Game Gear': 'Sega Game Gear', '32X': 'Sega 32X' };
const oldSys = it => !!(it && OLD_SYS[it.sys]) && !!(it.sys = OLD_SYS[it.sys]);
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
    async all() { const l = (await tx('readonly', s => s.getAll())) || []; for (const it of l) if (oldSys(it)) await this.put(it); return l; },
    async get(id) { const it = await tx('readonly', s => s.get(id)); if (oldSys(it)) await this.put(it); return it; },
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
    // older libraries: folder «Игры» is now «Файлы»; long Windows names («Windows 95 и новее») are just «Windows»; short console names → full
    let fixed = false;
    for (const it of Object.values(index)) {
      if (it.gameFile && it.gameFile.startsWith('Игры/')) { it.gameFile = 'Файлы/' + it.gameFile.slice(5); fixed = true; }
      if (isWinSys(it.sys) && it.sys !== 'Windows') { it.sys = 'Windows'; fixed = true; }
      if (oldSys(it)) fixed = true;
    }
    if (fixed) await save();
    return index;
  }
  const save = () => inv('write_text', { rel: 'library.json', text: JSON.stringify(index, null, 1) });
  const write = (rel, data) => inv('write_bytes', data, { headers: { rel: encodeURIComponent(rel) } });
  // Windows: big files come over the app's own local server (the usual way is very slow there); elsewhere it gives nothing
  let http;
  const httpBase = async () => { if (http === undefined) { try { http = await inv('lib_http') || null; } catch (e) { http = null; } } return http; };
  // onp(got, total): how much of the file has arrived (total 0 when unknown)
  const fetchBlob = async (rel, onp) => {
    const base = await httpBase();
    let r;
    // if the local server can't be reached (a firewall, a stricter WebView), the usual slow way still works
    try { r = await fetch(base ? base + rel.split('/').map(encodeURIComponent).join('/') : url(rel)); }
    catch (e) { if (!base) throw e; http = null; r = await fetch(url(rel)); }
    if (!r.ok) throw new Error('нет файла ' + rel);
    if (!onp || !r.body) return r.blob();
    const total = +r.headers.get('content-length') || 0, rd = r.body.getReader(), parts = [];
    let got = 0;
    for (;;) { const { done, value } = await rd.read(); if (done) break; parts.push(value); got += value.length; onp(got, total); }
    return new Blob(parts);
  };
  return {
    async all() { return Object.values(await load()); },
    async get(id, onp) {
      const it = (await load())[id]; if (!it) return null;
      const full = Object.assign({}, it);
      full.blob = await fetchBlob(it.gameFile, onp);
      if (it.stateFile) full.state = await (await fetchBlob(it.stateFile)).arrayBuffer();
      return full;
    },
    async put(it) { const m = Object.assign({}, it); delete m.blob; delete m.state; delete m.cover; (await load())[it.id] = m; await save(); },
    async addFile(item, file, onp) {
      const old = (await load())[item.id];
      item.gameFile = old && old.gameFile || 'Файлы/' + safe(item.name);
      if (!old) {
        // in parts of 32 МБ: the page shows how far it got, and a big file is never held in memory whole
        const CH = 32 * 1024 * 1024;
        for (let o = 0; o === 0 || o < file.size; o += CH) {
          const part = new Uint8Array(await file.slice(o, o + CH).arrayBuffer());
          await inv('write_bytes', part, { headers: { rel: encodeURIComponent(item.gameFile), append: o ? '1' : '0' } });
          if (onp) onp(file.size ? Math.min(1, (o + CH) / file.size) : 1);
        }
      }
      Object.assign(item, { coverFile: old && old.coverFile, stateFile: old && old.stateFile });
      await this.put(item);
    },
    async patch(it, fields) {
      const base = safe(it.name);   // with the extension: «Mario.nes» and «Mario.zip» get their own cover and save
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
      // Windows app: the item's disc out of the virtual drive first, or its folder can't go to the Recycle Bin (Mac: nothing)
      if (it.win && it.win.bottle) { try { await inv('win_release', { id: it.id }); } catch (e) {} }
      for (const f of [it.gameFile, it.coverFile, it.stateFile, it.win && it.win.bottle, it.mac && it.mac.dir]) if (f) { try { await inv('trash', { rel: f }); } catch (e) {} }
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
  get: (id, onp) => STORE.get(id, onp),
  async add(file, onp) {
    try { !IS_APP && navigator.storage && navigator.storage.persist && navigator.storage.persist(); } catch (e) {}
    const id = file.name + '|' + file.size;
    const old = IS_APP ? (await STORE.all()).find(x => x.id === id) : await STORE.get(id);
    const item = Object.assign({}, old || {}, { id, name: file.name, title: old ? old.title : cleanTitle(file.name), size: file.size,
      sys: old ? old.sys : guessSys(file.name), added: old ? old.added : Date.now(), played: Date.now() });
    if (!old || (/\.(iso|bin|img)$/i.test(file.name) && !['PSP', 'PS2'].includes(old.sys))) { const d = await sniffDisc(file); if (d) item.sys = d; }
    await STORE.addFile(item, file, onp); return item;
  },
  // App only: a file that is already in the library folder (e.g. one installer taken out of an archive) becomes an item.
  // The same file (name and size) already in the library is kept as it is — never a second copy.
  async addExisting({ rel, name, size, sys }) {
    const id = name + '|' + size;
    const old = (await STORE.all()).find(x => x.id === id); if (old) return old;
    const item = { id, name, title: cleanTitle(name), size, sys: sys || guessSys(name), added: Date.now(), played: Date.now(), gameFile: rel };
    await STORE.put(item); return item;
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

function itemSize(g) { return g.size + coverSize(g) + stateSize(g) + (g.win && g.win.size || 0) + (g.mac && g.mac.size || 0); }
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
// Native-engine systems (desktop app only): systems.js
const NATIVE_ENGINE = SYS.NATIVE;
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
    // off / method / csize: where the packed file starts — lets us peek at the start of an .exe (zipHead)
    out.push({ name, size: usize, crc: cd.getUint32(p + 16, true).toString(16).toUpperCase().padStart(8, '0'), enc: !!(cd.getUint16(p + 8, true) & 1), off: cd.getUint32(p + 42, true), method: cd.getUint16(p + 10, true), csize: cd.getUint32(p + 20, true) });
    p += 46 + nl + el + cl;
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
// A program for Mac inside the archive: a folder «….app» with Contents/Info.plist or Contents/MacOS/
const MAC_APP_RE = /(^|[\/\\])[^\/\\]+\.app[\/\\]Contents[\/\\](Info\.plist$|MacOS[\/\\])/i;
const verdictFromList = list => {
  if (list.some(x => x.enc)) return { kind: 'password' };
  // .app: a "wrapper" with Windows programs inside (its own Wine + the game) is a Windows item; otherwise a Mac program
  if (list.some(x => MAC_APP_RE.test(x.name)))
    return list.some(x => /\.(exe|msi)$/i.test(x.name) && !/(^|\/)__MACOSX\//.test(x.name)) ? { kind: 'windows', archive: true, wrapper: true } : { kind: 'mac', archive: true };
  if (list.some(x => /\.(cso|zso|pbp)$/i.test(x.name) || /(^|[\/\\])PSP_GAME[\/\\]/i.test(x.name))) return { kind: 'heavy', sys: 'PSP', archive: true };
  if (list.some(x => /\.(jso|dax)$/i.test(x.name))) return { kind: 'unsupported', msg: 'В&nbsp;архиве образ PSP в&nbsp;формате JSO или DAX&nbsp;— его движок не&nbsp;открывает. Перепакуйте его в&nbsp;.iso или .cso (например, программой UMDGen) и&nbsp;бросьте снова.' };
  if (list.some(x => /\.ecm$/i.test(x.name))) return { kind: 'unsupported', msg: 'В&nbsp;архиве образ в&nbsp;формате ECM. Сначала раскодируйте его в&nbsp;.bin программой unecm, потом бросьте .bin и&nbsp;.cue.' };
  if (list.some(x => DISC_RE.test(x.name) && x.size > BIG_DISC)) return { kind: 'heavy', sys: 'PS2 или PSP', archive: true };
  // a CD-sized image: PS1, Sega CD … or a PS2 CD. Only the app can tell (it unpacks and looks inside)
  if (list.some(x => /\.(bin|img|iso)$/i.test(x.name) && x.size > 100 * 1024 * 1024)) return { kind: 'cd-archive' };
  if (list.some(x => /\.(dll|msi|cab)$/i.test(x.name))) return { kind: 'windows', archive: true };
  return null;
};
// First bytes of one file inside a zip, without unpacking the rest (stored or deflate — the usual zip methods)
async function zipHead(file, e, n = 4096) {
  if (e.off == null || e.off === 0xffffffff || e.enc) return null;
  const lh = new DataView(await file.slice(e.off, e.off + 30).arrayBuffer());
  if (lh.byteLength < 30 || lh.getUint32(0, true) !== 0x04034b50) return null;
  const start = e.off + 30 + lh.getUint16(26, true) + lh.getUint16(28, true);
  const raw = file.slice(start, start + Math.min(e.csize || 0, 256 * 1024));
  if (e.method === 0) return new Uint8Array(await raw.slice(0, n).arrayBuffer());
  if (e.method !== 8 || typeof DecompressionStream === 'undefined') return null;
  const rd = raw.stream().pipeThrough(new DecompressionStream('deflate-raw')).getReader();
  const out = new Uint8Array(n); let got = 0;
  try { while (got < n) { const { value, done } = await rd.read(); if (done) break; const k = Math.min(value.length, n - got); out.set(value.subarray(0, k), got); got += k; } } catch (err) {}
  try { rd.cancel(); } catch (err) {}
  return out.subarray(0, got);
}
// "MZ" + a PE / NE header = a Windows program; plain MZ = DOS. null when the header lies beyond what we read
function headIsWindows(b) {
  if (!b || b.length < 64 || b[0] !== 0x4D || b[1] !== 0x5A) return false;
  const pe = b[0x3C] | b[0x3D] << 8 | b[0x3E] << 16 | b[0x3F] << 24;
  if (pe < 0 || pe + 2 > b.length) return null;
  const sig = String.fromCharCode(b[pe], b[pe + 1]);
  return sig === 'PE' || sig === 'NE';
}
// A zip with programs but no .dll inside: Windows or DOS? Look at the main program itself — the biggest .exe that is
// not an installer or helper (a DOS game's main file is DOS, a Windows game's is Windows). General rule, no game list.
const mainExe = list => list.filter(x => /\.exe$/i.test(x.name) && !/(^|\/)__MACOSX\//.test(x.name))
  .filter(x => !/(^|[\/\\])(setup|install|unins|uninst|dosbox)[^\/\\]*$/i.test(x.name))
  .sort((a, b) => b.size - a.size)[0];
async function zipIsWindows(file, list) {
  const main = mainExe(list);
  if (!main) return false;
  try { return (await headIsWindows(await zipHead(file, main))) === true; } catch (e) { return false; }
}
// Same rule for RAR / 7z / tar: libarchive unpacks only the main .exe (a "solid" archive is decoded up to it) and we read its start
const ARC_PEEK_MAX = 150 * 1024 * 1024;
async function arcIsWindows(file) {
  if (file.size > ARC_PEEK_MAX) return false;
  try {
    const { Archive } = await import('./engines/libarchive/libarchive.js');
    Archive.init({ workerUrl: new URL('engines/libarchive/worker-bundle.js', location.href).href });
    const arc = await Archive.open(file);
    if (await arc.hasEncryptedData().catch(() => null)) return false;
    const items = (await arc.getFilesArray()).map(x => ({ name: (x.path || '') + (x.file && x.file.name || ''), size: x.file && x.file.size || 0, f: x.file }));
    const main = mainExe(items);
    if (!main || !main.f || !main.f.extract) return false;
    const one = await main.f.extract();
    return headIsWindows(new Uint8Array(await one.slice(0, 4096).arrayBuffer())) === true;
  } catch (e) { return false; }
}
// Looks at a file before it goes to the library. Returns null (ordinary game) or
// { kind: 'heavy', sys, archive } — PSP / PS2, only in the app;
// { kind: 'password' } — archive with a password; { kind: 'unsupported', msg } — format we can't open.
// What kind of archive this really is, by its first bytes ("signature") — names lie: a 7z is sometimes called .zip
function archSig(b) {
  if (!b || b.length < 6) return null;
  if (b[0] === 0x50 && b[1] === 0x4B && (b[2] === 3 || b[2] === 5 || b[2] === 7)) return 'zip';
  if (b[0] === 0x52 && b[1] === 0x61 && b[2] === 0x72 && b[3] === 0x21 && b[4] === 0x1A && b[5] === 0x07) return 'rar';
  if (b[0] === 0x37 && b[1] === 0x7A && b[2] === 0xBC && b[3] === 0xAF && b[4] === 0x27 && b[5] === 0x1C) return '7z';
  return null;
}
async function archKind(file) { try { return archSig(new Uint8Array(await file.slice(0, 8).arrayBuffer())); } catch (e) { return null; } }
async function inspectFile(file) {
  let ext = (file.name.split('.').pop() || '').toLowerCase();
  const ak = await archKind(file);
  if (ak && ak !== ext) { ext = ak; try { IS_APP && window.__TAURI__.core.invoke('core_log', { text: 'архив «' + file.name + '» на самом деле ' + ak }); } catch (e) {} }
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
    const v = verdictFromList(list);
    if (v) return v;
    // no .dll: a Windows game (e.g. one .exe + its data) or a DOS game? Decided by the main .exe itself
    if (!mainExe(list)) return null;
    const win = ext === 'zip' ? await zipIsWindows(file, list) : await arcIsWindows(file);
    return win ? { kind: 'windows', archive: true } : null;
  }
  if (ext === '7z' || /\.(tar|tgz|gz|xz|txz|bz2|tbz2|zst)$/i.test(file.name)) {
    // the browser has to unpack a 7z/tar whole in the tab's memory just to look inside: up to 200 MB is fine
    // (the app keeps its 150 MB and unpacks bigger ones itself)
    if (file.size > (IS_APP ? 150 : 200) * 1024 * 1024) return { kind: 'heavy', sys: 'Большой архив', archive: true, big: true };
    let list = []; try { list = await listWithLibarchive(file); } catch (e) {}
    const v = verdictFromList(list);
    if (v || !mainExe(list)) return v;
    return await arcIsWindows(file) ? { kind: 'windows', archive: true } : null;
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

// ---- keyboard for consoles (EmulatorJS). Actions are the emulator's button numbers (16–23 = sticks).
// Two presets per kind of pad: «Классика» (arrows + Z X C) and «Две руки» (WASD + I J K L like PS2); own keys per file in g.ctl.
const PADCTL = (() => {
  const dirs = [['4', '↑'], ['6', '←'], ['5', '↓'], ['7', '→']];
  const ACTIONS = {
    two:  [['Крестовина', dirs], ['face', [['0', 'B'], ['8', 'A']]], ['rest', [['2', 'Select'], ['3', 'Start']]]],
    snes: [['Крестовина', dirs], ['face', [['0', 'B'], ['8', 'A'], ['1', 'Y'], ['9', 'X']]], ['rest', [['10', 'L'], ['11', 'R'], ['2', 'Select'], ['3', 'Start']]]],
    gba:  [['Крестовина', dirs], ['face', [['0', 'B'], ['8', 'A']]], ['rest', [['10', 'L'], ['11', 'R'], ['2', 'Select'], ['3', 'Start']]]],
    md:   [['Крестовина', dirs], ['face', [['1', 'A'], ['0', 'B'], ['8', 'C'], ['10', 'X'], ['9', 'Y'], ['11', 'Z']]], ['rest', [['2', 'Mode'], ['3', 'Start']]]],
    sms:  [['Крестовина', dirs], ['face', [['0', '1'], ['8', '2']]], ['rest', [['3', 'Start']]]],
    psx:  [['Крестовина', dirs], ['face', [['0', '×'], ['8', '○'], ['1', '□'], ['9', '△']]], ['rest', [['10', 'L1'], ['11', 'R1'], ['12', 'L2'], ['13', 'R2'], ['2', 'Select'], ['3', 'Start']]]],
    n64:  [['Стик', [['19', '↑'], ['17', '←'], ['18', '↓'], ['16', '→']]], ['Крестовина', dirs], ['C-кнопки', [['23', '↑'], ['21', '←'], ['22', '↓'], ['20', '→']]],
           ['face', [['0', 'A'], ['1', 'B'], ['12', 'Z']]], ['rest', [['10', 'L'], ['11', 'R'], ['3', 'Start']]]],
  };
  const K = s => s.split(' ').map(c => /^[A-Z]$/.test(c) ? 'Key' + c : /^[0-9]$/.test(c) ? 'Digit' + c : c);
  const set = o => { const m = {}; for (const a in o) m[a] = K(o[a]); return m; };
  const ARROWS = { 4: 'ArrowUp', 6: 'ArrowLeft', 5: 'ArrowDown', 7: 'ArrowRight' }, WASD = { 4: 'W', 6: 'A', 5: 'S', 7: 'D' };
  const SS = { 2: 'V', 3: 'Enter' };
  const P = (classic, two) => [['classic', 'Классика', 'стрелки и Z X C', set(classic)], ['twohand', 'Две руки', 'WASD и I J K L, как у PS2', set(two)]];
  const PRESETS = {
    two:  P({ ...ARROWS, ...SS, 0: 'Z', 8: 'X' }, { ...WASD, ...SS, 0: 'J', 8: 'K' }),
    snes: P({ ...ARROWS, ...SS, 0: 'Z', 8: 'X', 1: 'A', 9: 'S', 10: 'Q', 11: 'E' }, { ...WASD, ...SS, 1: 'J', 0: 'K', 8: 'L', 9: 'I', 10: 'Q', 11: 'E' }),
    gba:  P({ ...ARROWS, ...SS, 0: 'Z', 8: 'X', 10: 'Q', 11: 'E' }, { ...WASD, ...SS, 0: 'J', 8: 'K', 10: 'Q', 11: 'E' }),
    md:   P({ ...ARROWS, ...SS, 1: 'Z', 0: 'X', 8: 'C', 10: 'A', 9: 'S', 11: 'D' }, { ...WASD, ...SS, 1: 'J', 0: 'K', 8: 'L', 10: 'U', 9: 'I', 11: 'O' }),
    sms:  P({ ...ARROWS, 3: 'Enter', 0: 'Z', 8: 'X' }, { ...WASD, 3: 'Enter', 0: 'J', 8: 'K' }),
    psx:  P({ ...ARROWS, ...SS, 0: 'X', 1: 'Z', 8: 'C', 9: 'S', 10: 'Q', 11: 'E', 12: '1', 13: '3' }, { ...WASD, ...SS, 9: 'I', 1: 'J', 0: 'K', 8: 'L', 10: 'Q', 11: 'E', 12: '1', 13: '3' }),
    n64:  P({ 19: 'ArrowUp', 17: 'ArrowLeft', 18: 'ArrowDown', 16: 'ArrowRight', 4: 'T', 6: 'F', 5: 'G', 7: 'H', 23: 'I', 21: 'J', 22: 'K', 20: 'L', 0: 'X', 1: 'Z', 12: 'Space', 10: 'Q', 11: 'E', 3: 'Enter' },
            { 19: 'W', 17: 'A', 18: 'S', 16: 'D', 4: 'T', 6: 'F', 5: 'G', 7: 'H', 23: 'ArrowUp', 21: 'ArrowLeft', 22: 'ArrowDown', 20: 'ArrowRight', 0: 'K', 1: 'J', 12: 'Space', 10: 'Q', 11: 'E', 3: 'Enter' }),
  };
  const KIND = SYS.PAD; // layout kind per system: systems.js
  // final map for a file: its preset, then its own keys (an own key is taken away from other buttons)
  function map(kind, ctl) {
    const c = ctl || {}, ps = PRESETS[kind]; if (!ps) return null;
    const p = ps.find(x => x[0] === c.preset) || ps[0];
    const m = {}; for (const a in p[3]) m[a] = p[3][a].slice();
    for (const [a, code] of Object.entries(c.over || {})) { for (const b in m) m[b] = m[b].filter(k => k !== code); m[a] = [code]; }
    return { preset: p[0], map: m };
  }
  return { ACTIONS, PRESETS, kindOf: name => KIND[name] || null, map };
})();
