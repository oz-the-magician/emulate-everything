// Library: in the browser games live in IndexedDB; in the desktop app (Tauri)
// they are ordinary files in Documents/Emulate Everything (Игры, Обложки, Сохранения).
const IS_APP = !!(window.__TAURI__ && window.__TAURI__.core);

const EXT_SYS = { nes:'NES', sfc:'SNES', smc:'SNES', n64:'Nintendo 64', z64:'Nintendo 64', v64:'Nintendo 64', gb:'Game Boy', gbc:'Game Boy Color', gba:'GBA',
  md:'Mega Drive', gen:'Mega Drive', smd:'Mega Drive', sms:'Master System', gg:'Game Gear', '32x':'32X', a26:'Atari 2600', exe:'DOS', com:'DOS' };
const guessSys = n => EXT_SYS[(n.split('.').pop() || '').toLowerCase()] || null;
const cleanTitle = n => n.replace(/\.[^.]+$/, '').replace(/[_.]+/g, ' ').replace(/\s*[\[(][^\])]*[\])]/g, '').trim() || n;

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
      item.gameFile = old && old.gameFile || 'Игры/' + safe(item.name);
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
      for (const f of [it.gameFile, it.coverFile, it.stateFile]) if (f) { try { await inv('trash', { rel: f }); } catch (e) {} }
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

function itemSize(g) { return g.size + coverSize(g) + stateSize(g); }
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
