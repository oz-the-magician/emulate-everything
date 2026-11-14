// Библиотека: игры хранятся в браузере (IndexedDB) и не пропадают после закрытия вкладки.
const LIB = (() => {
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
  const EXT = { nes:'NES', sfc:'SNES', smc:'SNES', n64:'Nintendo 64', z64:'Nintendo 64', v64:'Nintendo 64', gb:'Game Boy', gbc:'Game Boy Color', gba:'GBA',
    md:'Mega Drive', gen:'Mega Drive', smd:'Mega Drive', sms:'Master System', gg:'Game Gear', '32x':'32X', a26:'Atari 2600', exe:'DOS', com:'DOS' };
  const guess = n => EXT[(n.split('.').pop() || '').toLowerCase()] || null;
  const clean = n => n.replace(/\.[^.]+$/, '').replace(/[_.]+/g, ' ').replace(/\s*[\[(][^\])]*[\])]/g, '').trim() || n;
  return {
    async all() { return (await tx('readonly', s => s.getAll())) || []; },
    async get(id) { return tx('readonly', s => s.get(id)); },
    async add(file) {
      try { navigator.storage && navigator.storage.persist && navigator.storage.persist(); } catch (e) {}
      const id = file.name + '|' + file.size;
      const old = await this.get(id);
      const item = { id, name: file.name, title: clean(file.name), size: file.size, blob: file,
        sys: old ? old.sys : guess(file.name), cover: old ? old.cover : null, state: old ? old.state : null, stateAt: old ? old.stateAt : null, added: old ? old.added : Date.now(), played: Date.now() };
      await tx('readwrite', s => s.put(item)); return item;
    },
    async setSys(id, sys) { const it = await this.get(id); if (!it) return; it.sys = sys; it.played = Date.now(); it.launched = Date.now(); await tx('readwrite', s => s.put(it)); },
    async patch(id, fields) { const it = await this.get(id); if (!it) return; Object.assign(it, fields); await tx('readwrite', s => s.put(it)); return it; },
    async remove(id) { await tx('readwrite', s => s.delete(id)); },
    async clear() { await tx('readwrite', s => s.clear()); },
  };
})();
function fmtSize(b) { const u = ['Б','КБ','МБ','ГБ']; let i = 0; while (b >= 1024 && i < 3) { b /= 1024; i++; }
  return (i ? b.toFixed(b < 10 ? 1 : 0) : b).toString().replace('.', ',') + ' ' + u[i]; }
function plural(n, a, b, c) { const m = n % 10, h = n % 100; return m === 1 && h !== 11 ? a : m >= 2 && m <= 4 && (h < 12 || h > 14) ? b : c; }
function itemSize(g) { return g.size + (g.cover ? g.cover.size : 0) + (g.state ? g.state.byteLength : 0); }
// Уменьшает картинку до 600 px по длинной стороне и сохраняет в JPEG
async function makeCover(file) {
  const bmp = await createImageBitmap(file); const k = Math.min(1, 600 / Math.max(bmp.width, bmp.height));
  const c = document.createElement('canvas'); c.width = Math.round(bmp.width * k); c.height = Math.round(bmp.height * k);
  c.getContext('2d').drawImage(bmp, 0, 0, c.width, c.height);
  return new Promise(ok => c.toBlob(ok, 'image/jpeg', 0.85));
}
