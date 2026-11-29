// ===== Covers: found automatically in the open libretro database (libretro-thumbnails) =====
// Cartridges: by the file's checksum (CRC32) in the No-Intro lists → exact game name → its box art.
// Discs, DOS and anything the checksum didn't find: by the file name, only on an exact match of the title.
// We keep no covers ourselves: each one is downloaded on the user's side, for the user's own file.
// The user's own cover always wins; a cover the user removed is not searched again automatically.

const COVERS = (() => {
  // our system names (short from the extension, long from the player) → libretro system names; crc: look the checksum up
  const MAP = [
    [/^(NES|NES \/ Dendy)$/, ['Nintendo - Nintendo Entertainment System'], true],
    [/^(SNES|Super Nintendo)$/, ['Nintendo - Super Nintendo Entertainment System'], true],
    [/^Nintendo 64$/, ['Nintendo - Nintendo 64'], true],
    [/^(Game Boy|Game Boy Color|Game Boy \/ Color)$/, ['Nintendo - Game Boy', 'Nintendo - Game Boy Color'], true],
    [/^(GBA|Game Boy Advance)$/, ['Nintendo - Game Boy Advance'], true],
    [/^(Sega )?Mega Drive$/, ['Sega - Mega Drive - Genesis'], true],
    [/^(Sega )?Master System$/, ['Sega - Master System - Mark III'], true],
    [/^(Sega )?Game Gear$/, ['Sega - Game Gear'], true],
    [/^(Sega )?32X$/, ['Sega - 32X'], true],
    [/^Atari 2600$/, ['Atari - 2600'], true],
    [/^Atari 7800$/, ['Atari - 7800'], true],
    [/^(Atari )?Lynx$/, ['Atari - Lynx'], true],
    [/^PC Engine$/, ['NEC - PC Engine - TurboGrafx 16'], true],
    [/^Neo Geo Pocket$/, ['SNK - Neo Geo Pocket Color', 'SNK - Neo Geo Pocket'], true],
    [/^WonderSwan$/, ['Bandai - WonderSwan Color', 'Bandai - WonderSwan'], true],
    [/^ColecoVision$/, ['Coleco - ColecoVision'], true],
    [/^(PS1|PlayStation|PlayStation 1)$/, ['Sony - PlayStation'], false],
    [/^(PS2|PlayStation 2)$/, ['Sony - PlayStation 2'], false],
    [/^PSP$/, ['Sony - PlayStation Portable'], false],
    [/^Sega CD$/, ['Sega - Mega-CD - Sega CD'], false],
    [/^DOS$/, ['DOS'], false],
  ];
  let log = () => {};   // set by the page: a line per search into the engine log («посмотри журнал»)
  const sysOf = s => { for (const [re, list, crc] of MAP) if (re.test(s || '')) return { list, crc }; return null; };
  const RAW = 'https://raw.githubusercontent.com/libretro-thumbnails/';
  const SRV = 'https://thumbnails.libretro.com/';
  const DAT = 'https://raw.githubusercontent.com/libretro/libretro-database/master/metadat/no-intro/';
  const API = 'https://api.github.com/repos/libretro-thumbnails/';
  const MONTH = 30 * 24 * 3600 * 1000;

  // ---- network: a failed or refused request is «no connection», never «not found» ----
  class NetError extends Error {}
  async function net(url) {
    let r; try { r = await fetch(url); } catch (e) { throw new NetError('нет связи: ' + url.split('/')[2]); }
    if (r.status === 403 || r.status === 429 || r.status >= 500) throw new NetError('сервер ответил ' + r.status + ' (' + url.split('/')[2] + ')');
    return r;
  }
  // after a failure the automatic search sleeps for an hour (no hammering the network or GitHub's limit); buttons still work
  const PAUSE = 'ee-cover-pause';
  const paused = () => { try { return Date.now() < +(localStorage.getItem(PAUSE) || 0); } catch (e) { return false; } };
  const pause = () => { try { localStorage.setItem(PAUSE, String(Date.now() + 3600 * 1000)); } catch (e) {} };

  // ---- settings ----
  const KEY = 'ee-autocover';
  const auto = () => { try { return localStorage.getItem(KEY) !== 'off'; } catch (e) { return true; } };
  const setAuto = on => { try { localStorage.setItem(KEY, on ? 'on' : 'off'); } catch (e) {} };

  // ---- small cache of the lists (IndexedDB, works in the browser and in the app) ----
  let dbp;
  const db = () => dbp || (dbp = new Promise((ok, no) => {
    const r = indexedDB.open('ee-covers', 1);
    r.onupgradeneeded = () => r.result.createObjectStore('kv');
    r.onsuccess = () => ok(r.result); r.onerror = () => no(r.error);
  }));
  const cget = async k => { try { const d = await db(); return await new Promise(ok => { const q = d.transaction('kv').objectStore('kv').get(k); q.onsuccess = () => ok(q.result); q.onerror = () => ok(null); }); } catch (e) { return null; } };
  const cput = async (k, v) => { try { const d = await db(); await new Promise(ok => { const t = d.transaction('kv', 'readwrite'); t.objectStore('kv').put(v, k); t.oncomplete = ok; t.onerror = ok; }); } catch (e) {} };
  const mem = {};
  async function cached(k, load) {
    if (mem[k]) return mem[k];
    const c = await cget(k);
    if (c && Date.now() - c.at < MONTH) return (mem[k] = c.v);
    try { const v = await load(); await cput(k, { at: Date.now(), v }); return (mem[k] = v); }
    catch (e) { if (c) return (mem[k] = c.v); throw e; }   // offline: an old list is better than none
  }

  // checksum → game name, from the No-Intro list of the system (downloaded once, ~0.1–3 MB)
  const crcIndex = sys => cached('crc:' + sys, async () => {
    const r = await net(DAT + encodeURIComponent(sys) + '.dat'); if (!r.ok) throw new NetError('список ' + sys + ': ' + r.status);
    const txt = await r.text(), out = {};
    for (const m of txt.matchAll(/\n\tname "((?:[^"\\]|\\.)*)"[\s\S]*?\n\)/g))
      for (const c of m[0].matchAll(/ crc ([0-9A-Fa-f]{8}) /g)) out[c[1].toUpperCase()] = m[1];
    return out;
  });
  // names of all box arts that exist for the system (two requests to GitHub, then kept)
  const boxNames = sys => cached('names:' + sys, async () => {
    const repo = API + sys.replace(/ /g, '_') + '/git/trees/';
    const tree = async u => { const r = await net(u); const j = r.ok ? await r.json() : null;
      if (!j || !Array.isArray(j.tree)) throw new NetError('GitHub не отдал список (' + r.status + ')'); return j.tree; };
    const t = (await tree(repo + 'master')).find(x => x.path === 'Named_Boxarts'); if (!t) return [];
    return (await tree(repo + t.sha)).map(x => x.path).filter(p => /\.png$/i.test(p)).map(p => p.slice(0, -4));
  });

  // ---- checksum ----
  let TABLE;
  function crc32(u8) {
    if (!TABLE) { TABLE = new Uint32Array(256); for (let n = 0; n < 256; n++) { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; TABLE[n] = c >>> 0; } }
    let c = 0xffffffff; for (let i = 0; i < u8.length; i++) c = TABLE[(c ^ u8[i]) & 0xff] ^ (c >>> 8);
    return ((c ^ 0xffffffff) >>> 0).toString(16).toUpperCase().padStart(8, '0');
  }
  // the checksums worth looking up: the whole file, and without a copier header (NES 16 bytes, SNES 512)
  async function crcsOf(file) {
    if (!file) return [];
    if (/\.zip$/i.test(file.name)) {   // a zip already knows the checksum of each file inside — nothing to unpack
      try { return (await zipEntries(file)).filter(e => e.size && !/\/$/.test(e.name)).sort((a, b) => b.size - a.size).slice(0, 4).map(e => e.crc); } catch (e) { return []; }
    }
    if (/\.(7z|rar)$/i.test(file.name) || file.size > 64 * 1024 * 1024) return [];
    const u8 = new Uint8Array(await file.arrayBuffer()), out = [crc32(u8)];
    if (u8[0] === 0x4e && u8[1] === 0x45 && u8[2] === 0x53 && u8[3] === 0x1a) out.push(crc32(u8.subarray(16)));
    if (u8.length % 1024 === 512) out.push(crc32(u8.subarray(512)));
    return out;
  }

  // ---- names ----
  const norm = s => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').replace(/\.[a-z0-9]{1,4}$/i, '').replace(/[\[(][^\])]*[\])]/g, ' ').replace(/_/g, ' ').toLowerCase()
    .replace(/, the(?=\s*(-|:|$))/g, ' ').replace(/^\s*the\s+/, '').replace(/&/g, ' and ').replace(/[^a-z0-9а-яё]+/g, '');
  // a query that would match anything: too short or a generic word from a disc dump
  const vague = q => q.length < 4 || /^(game|games|disc|disk|track\d*|setup|install|image|rom|cd\d*|dvd|untitled|test|new|main|data|boot)$/.test(q);
  const tags = s => (s.match(/\(([^)]*)\)/g) || []).map(t => t.slice(1, -1).toLowerCase());
  const REG = ['usa', 'world', 'europe', 'usa, europe', 'japan, usa', 'japan'];
  function pick(cands, wantName) {
    const want = tags(wantName || '');
    const score = n => { const t = tags(n); let s = 0;
      for (const w of want) if (t.includes(w)) s += 10;                          // same region / disc as the file
      const r = t.map(x => REG.indexOf(x)).filter(i => i >= 0); s += r.length ? 6 - Math.min(...r) : 0;
      if (t.some(x => /beta|proto|demo|sample|kiosk|pirate|hack|unl|aftermarket|program/.test(x))) s -= 20;
      return s - t.length * 0.1; };
    return cands.slice().sort((a, b) => score(b) - score(a))[0];
  }
  const fileName = n => n.replace(/[&*\/:`<>?\\|"]/g, '_');   // how libretro names the picture files

  async function download(sys, name) {
    const f = encodeURIComponent(fileName(name) + '.png');
    const img = async r => { const b = await r.blob(); return b.size > 200 && /^image\//.test(b.type || 'image/png') ? b : null; };
    try { const r = await net(RAW + sys.replace(/ /g, '_') + '/master/Named_Boxarts/' + f); return r.ok ? img(r) : null; }   // 404 = there is no such picture
    catch (e) { if (!(e instanceof NetError)) throw e; }
    const r = await net(SRV + encodeURIComponent(sys) + '/Named_Boxarts/' + f); return r.ok ? img(r) : null;               // GitHub unreachable: libretro's own server
  }

  // Finds the box art for one library item. Returns 'found' | 'none' | 'nosys' | 'error'
  async function find(g, file) {
    let sysName = g.sys;
    if (!sysName && file && /\.zip$/i.test(file.name)) {   // a zip with a ROM inside: the inner file says which system
      try { const e = (await zipEntries(file)).sort((a, b) => b.size - a.size)[0]; sysName = e && guessSys(e.name); } catch (e) {}
    }
    const s = sysOf(sysName); if (!s) { log('обложка: ' + g.name + ' — система «' + (sysName || '?') + '» не из базы'); return 'nosys'; }
    try {
      let exact = null;
      if (s.crc) {
        let crcs = g.crcs;   // counted once and kept with the file — the file is not read again
        if (!crcs) {
          if (!file) { try { const full = await LIB.get(g.id); file = full && full.blob && new File([full.blob], g.name); } catch (e) {} }
          crcs = await crcsOf(file); if (file) { try { await LIB.patch(g.id, { crcs }); g.crcs = crcs; } catch (e) {} }
        }
        log('обложка: ' + g.name + ' — отпечатки ' + (crcs.join(', ') || 'нет'));
        for (const sys of s.list) { if (exact || !crcs.length) break;
          const idx = await crcIndex(sys);
          for (const c of crcs) if (idx[c]) { exact = { sys, name: idx[c] }; break; } }
      }
      if (exact) { log('обложка: по отпечатку это «' + exact.name + '»'); const b = await download(exact.sys, exact.name); if (b) return save(g, b); log('обложка: картинки для «' + exact.name + '» нет, ищу по названию'); }
      // by name: the exact game name from the checksum if we have it, else the file name and the title
      const qs = [exact && exact.name, g.name, g.title].filter(Boolean).map(norm).filter(q => !vague(q));
      for (const sys of exact ? [exact.sys] : s.list) {
        if (!qs.length) break;
        const names = await boxNames(sys);
        const hits = names.filter(n => qs.includes(norm(n)));
        if (!hits.length) continue;
        const best = pick(hits, exact ? exact.name : g.name); log('обложка: по названию — «' + best + '»');
        const b = await download(sys, best); if (b) return save(g, b);
      }
      log('обложка: ' + g.name + ' — не найдено'); return 'none';
    } catch (e) { log('обложка: ' + g.name + ' — ' + (e instanceof NetError ? '' : 'ошибка: ') + (e && e.message || e)); return e instanceof NetError ? 'error' : 'none'; }
  }
  async function save(g, blob) {
    const b = await makeCover(blob);
    const cur = (await LIB.all()).find(x => x.id === g.id);   // checked right before writing: the file may be gone, or have the user's own cover now
    if (!cur || coverSize(cur) || cur.coverOff) return 'found';
    await LIB.patch(g.id, { cover: b, coverAt: Date.now(), coverAuto: true });
    return 'found';
  }

  // one search at a time, in the background
  let chain = Promise.resolve(); const busy = new Map();   // id → the running search
  const last = new Map();                                    // id → how the last search ended (for this visit)
  function queue(g, file, onDone, force) {
    let p = busy.get(g.id);
    if (!p) {
      p = chain = chain.then(async () => {
        let r = 'error';
        if (!force && paused()) r = 'error';                          // the automatic search is asleep after a failure
        else { try { r = await find(g, file); } catch (e) {} if (r === 'error') pause(); }
        busy.delete(g.id); last.set(g.id, r);
        if (r !== 'error') { try { await LIB.patch(g.id, { coverTried: (g.sys || '') + '|1' }); } catch (e) {} }
        return r;
      });
      busy.set(g.id, p);
    }
    if (onDone) p.then(onDone);
    return p;
  }
  // automatic: only when switched on, the item has no cover, the user didn't remove one, and this system wasn't tried yet
  const wants = g => auto() && !paused() && !coverSize(g) && !g.coverOff && g.coverTried !== (g.sys || '') + '|1';
  return { auto, setAuto, find, queue, wants, sysOf, norm, crc32, busy: id => busy.has(id), last: id => last.get(id), setLog: f => { log = f; } };
})();
