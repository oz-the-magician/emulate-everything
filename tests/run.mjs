// Emulate Everything — automatic checks. Start with ./run.sh (it installs what is needed the first time).
// 1) every page's scripts read as one whole (catches two pieces of code with the same name);
// 2) tricky files (tests/fixtures.mjs) go through the same recognition the app uses — table «expected / got»;
// 3) every screen is opened in dark and light theme, on a computer and a phone — any script error fails.
// Runs in Chrome and in WebKit (the engine of Safari and of the Mac app). Nothing leaves the computer:
// the site is served locally and every request to the internet is blocked.
// Options: --chromium or --webkit (only one browser), --no-shots (no screenshots).
import { chromium, webkit } from 'playwright';
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { fixtures } from './fixtures.mjs';

// whatever goes wrong, the reason ends up in last-run.txt — so Claude can read it
const HERE0 = path.dirname(fileURLToPath(import.meta.url));
const crash = e => { const t = 'ПРОВЕРКА ОБОРВАЛАСЬ: ' + (e && e.stack || e); console.error(t); try { fs.writeFileSync(path.join(HERE0, 'last-run.txt'), (globalThis.__out || []).join('\n') + '\n' + t + '\n'); } catch (x) {} process.exit(2); };
process.on('uncaughtException', crash); process.on('unhandledRejection', crash);

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, '..');
const SHOTS = path.join(HERE, 'shots');
const args = process.argv.slice(2);
const NO_SHOTS = args.includes('--no-shots');
const BROWSERS = [[process.env.EE_CHROME === 'system' ? 'Chrome (установленный на Mac)' : 'Chrome', chromium, 'chromium'], ['WebKit (Safari, приложение для Mac)', webkit, 'webkit']]
  .filter(([, , id]) => !args.includes('--chromium') && !args.includes('--webkit') || args.includes('--' + id));

const out = globalThis.__out = [];                      // everything printed also goes to last-run.txt
const say = (s = '') => { console.log(s); out.push(s); };
let problems = 0; const skipped = [];
const fail = s => { problems++; say('   ✗ ' + s); };

// ---------- 1. scripts of each page, read together ----------
function checkScripts() {
  say('1. Скрипты страниц');
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'ee-check-'));
  for (const page of ['index.html', 'player.html', 'core-player.html', 'overlay.html']) {
    const file = path.join(ROOT, page); if (!fs.existsSync(file)) continue;
    const html = fs.readFileSync(file, 'utf8'); const parts = [];
    for (const m of html.matchAll(/<script([^>]*)>([\s\S]*?)<\/script>/g)) {
      const src = (m[1].match(/src="([^"]+)"/) || [])[1];
      if (src) { if (!src.startsWith('engines/') && fs.existsSync(path.join(ROOT, src))) parts.push(fs.readFileSync(path.join(ROOT, src), 'utf8')); }
      else if (!/type="module"/.test(m[1])) parts.push(m[2]);
    }
    if (!parts.length) continue;
    const all = path.join(tmp, page + '.js'); fs.writeFileSync(all, parts.join('\n;\n'));
    try { execFileSync(process.execPath, ['--check', all], { stdio: 'pipe' }); say('   ✓ ' + page); }
    catch (e) { fail(page + ' — ошибка в коде страницы:\n      ' + String(e.stderr || e.message).split('\n').filter(Boolean).slice(0, 6).join('\n      ')); }
  }
  fs.rmSync(tmp, { recursive: true, force: true });
}

// ---------- local web server, like serve.py ----------
const TYPES = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript', '.mjs': 'text/javascript', '.css': 'text/css', '.json': 'application/json',
  '.wasm': 'application/wasm', '.svg': 'image/svg+xml', '.png': 'image/png', '.ico': 'image/x-icon', '.woff2': 'font/woff2', '.webmanifest': 'application/manifest+json', '.data': 'application/octet-stream' };
function serve() {
  return new Promise(ok => {
    const srv = http.createServer((req, res) => {
      let p = decodeURIComponent(new URL(req.url, 'http://x').pathname); if (p.endsWith('/')) p += 'index.html';
      const file = path.join(ROOT, p);
      if (!file.startsWith(ROOT) || !fs.existsSync(file) || fs.statSync(file).isDirectory()) { res.writeHead(404); return res.end(); }
      res.writeHead(200, { 'Content-Type': TYPES[path.extname(file)] || 'application/octet-stream', 'Cache-Control': 'no-store',
        'Cross-Origin-Opener-Policy': 'same-origin', 'Cross-Origin-Embedder-Policy': 'credentialless' });
      fs.createReadStream(file).pipe(res);
    });
    srv.listen(0, '127.0.0.1', () => ok(srv));
  });
}

// ---------- 2. recognition of tricky files ----------
const b64 = a => Buffer.from(a).toString('base64');
async function checkFiles(ctx, base, label) {
  say(`2. Узнавание файлов · ${label}`);
  const list = fixtures(), rows = [];
  const lib = await ctx.newPage(); await lib.goto(base + 'index.html#home'); await lib.waitForFunction(() => typeof inspectFile === 'function');
  const pl = await ctx.newPage(); await pl.goto(base + 'player.html'); await pl.waitForFunction(() => typeof handle === 'function');
  for (const fx of list) {
    const arg = { name: fx.name, data: b64(fx.data) };
    const gotLib = await lib.evaluate(async ({ name, data }) => {
      const f = new File([Uint8Array.from(atob(data), c => c.charCodeAt(0))], name);
      if (NOT_GAME.test(f.name.split('.').pop())) return 'не игра';          // the same check as when a file is added
      const r = await inspectFile(f);
      if (!r) return 'обычный';
      return r.kind === 'heavy' ? 'только в приложении: ' + r.sys : r.kind === 'windows' ? (r.wrapper ? 'Windows (обёртка)' : r.archive ? 'Windows (архив)' : 'Windows')
        : r.kind === 'mac' ? 'Mac' : r.kind === 'password' ? 'с паролем' : r.kind === 'unsupported' ? 'не открывается' : r.kind === 'cd-archive' ? 'диск в архиве' : r.kind;
    }, arg).catch(e => 'сбой: ' + e.message.split('\n')[0]);
    let gotPl = null;
    if (fx.player) { await pl.goto(base + 'player.html'); await pl.waitForFunction(() => typeof handle === 'function'); }   // a clean page for every file
    if (fx.player) gotPl = await pl.evaluate(async ({ name, data }) => {
      await handle(new File([Uint8Array.from(atob(data), c => c.charCodeAt(0))], name));
      if (picked && picked.sys) return picked.sys;
      const note = document.querySelector('.note'), box = note && note.nextElementSibling;
      const n = box && box.tagName === 'DIV' ? box.querySelectorAll('button').length : 0;
      return n ? 'выбор из ' + n : 'не узнали';
    }, arg).catch(e => 'сбой: ' + e.message.split('\n')[0]);
    const names = await pl.evaluate(() => Object.fromEntries(Object.entries(SYSTEMS).map(([k, v]) => [k, v.name])));
    const nm = k => names[k] || k;
    const okLib = gotLib === fx.lib, okPl = !fx.player || gotPl === fx.player;
    rows.push({ fx, gotLib, gotPl, okLib, okPl, nm });
  }
  const good = rows.filter(r => r.okLib && r.okPl).length;
  say(`   ${good === rows.length ? '✓' : '✗'} ${good} из ${rows.length} файлов узнаны как ожидалось`);
  for (const r of rows) if (!r.okLib || !r.okPl) {
    if (!r.okLib) fail(`${r.fx.what} («${r.fx.name}»), библиотека: ожидалось «${r.fx.lib}», получилось «${r.gotLib}»`);
    if (!r.okPl) fail(`${r.fx.what} («${r.fx.name}»), консоль: ожидалось «${r.nm(r.fx.player)}», получилось «${r.nm(r.gotPl)}»`);
  }
  say('   Таблица:');
  const w = Math.max(...rows.map(r => r.fx.what.length));
  for (const r of rows) say(`   ${r.okLib && r.okPl ? '✓' : '✗'} ${r.fx.what.padEnd(w)}  │ библиотека: ${r.gotLib}${r.fx.player ? '  │ консоль: ' + r.nm(r.gotPl) : ''}`);
  await lib.close(); await pl.close();
}

// ---------- 3. every screen, both themes, computer and phone ----------
async function checkScreens(browser, base, label, id) {
  say(`3. Экраны · ${label}`);
  const errors = []; let shots = 0;
  const VIEWS = [['компьютер', { viewport: { width: 1440, height: 900 } }], ['телефон', { viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true }]];
  for (const [vname, vopt] of VIEWS) for (const theme of ['dark', 'light']) {
    const ctx = await browser.newContext({ ...vopt, serviceWorkers: 'block' });
    await guard(ctx);
    await ctx.addInitScript(t => { try { localStorage.setItem('ee-theme', t); localStorage.setItem('ee-autocover', 'off'); localStorage.setItem('ee-safari-note', '1'); } catch (e) {} }, theme);
    const page = await ctx.newPage(); let where = '';
    page.on('pageerror', e => errors.push(`${where}: ${e.message.split('\n')[0]}`));
    page.on('console', m => { if (m.type() === 'error' && !/Failed to load resource|net::ERR|ERR_FAILED|blocked/i.test(m.text())) errors.push(`${where}: ${m.text().split('\n')[0]}`); });
    const shot = async name => { if (NO_SHOTS) return; fs.mkdirSync(SHOTS, { recursive: true });
      await page.screenshot({ path: path.join(SHOTS, `${id}-${vname === 'телефон' ? 'phone' : 'desktop'}-${theme}-${name}.png`), fullPage: true }); shots++; };
    where = `${vname}, ${theme === 'dark' ? 'тёмная' : 'светлая'} тема, главная`;
    await page.goto(base + 'index.html#home'); await page.waitForTimeout(500);
    // a small library: a console game, a DOS game, a Windows program
    const ids = await page.evaluate(async files => {
      const out = [];
      for (const [name, data, sys] of files) { const it = await LIB.add(new File([Uint8Array.from(atob(data), c => c.charCodeAt(0))], name)); await LIB.patch(it.id, { sys }); out.push(it.id); }
      await refresh(); return out;
    }, fixtures().filter(f => ['Test Game (USA).nes', 'DOS Game.zip', 'Program.exe', 'Test Game.gb'].includes(f.name))
      .map(f => [f.name, b64(f.data), { 'Test Game (USA).nes': 'NES', 'DOS Game.zip': 'DOS', 'Program.exe': 'Windows', 'Test Game.gb': 'Game Boy' }[f.name]]));
    const screens = [['home', '#home', 'главная'], ['library', '#library', 'библиотека'], ['file', '#game/' + encodeURIComponent(ids[0]), 'экран файла'],
      ['file-windows', '#game/' + encodeURIComponent(ids[2]), 'экран Windows-файла'], ['settings', '#settings', 'настройки'], ['about', '#about', '«Что работает»']];
    for (const [name, hash, rus] of screens) {
      where = `${vname}, ${theme === 'dark' ? 'тёмная' : 'светлая'} тема, ${rus}`;
      await page.evaluate(h => { location.hash = h; }, hash); await page.waitForTimeout(450); await shot(name);
    }
    where = `${vname}, ${theme === 'dark' ? 'тёмная' : 'светлая'} тема, окно «Сообщить о проблеме»`;
    await page.evaluate(() => REPORT.open({ where: 'автопроверка' })); await page.waitForTimeout(300); await shot('report');
    await page.keyboard.press('Escape');
    // the console screen with a recognised file, and the PSP/PS2 screen outside the app (its honest message)
    where = `${vname}, экран консоли`;
    await page.goto(base + 'player.html'); await page.waitForFunction(() => typeof handle === 'function');
    await page.evaluate(async data => { await handle(new File([Uint8Array.from(atob(data), c => c.charCodeAt(0))], 'Test Game (USA).nes')); }, b64(fixtures()[0].data));
    await page.waitForTimeout(300); await shot('player');
    where = `${vname}, экран PSP/PS2`;
    await page.goto(base + 'core-player.html?engine=ppsspp&title=Test&rel=Files/test.iso&sys=PSP'); await page.waitForTimeout(400); await shot('core-player');
    await ctx.close();
  }
  if (errors.length) { fail(`ошибки в коде страниц (${errors.length}):`); for (const e of [...new Set(errors)].slice(0, 15)) say('      · ' + e); }
  else say(`   ✓ ошибок нет${NO_SHOTS ? '' : ` · снимков: ${shots} (папка tests/shots)`}`);
}

// nothing goes to the internet: covers search, fonts from elsewhere — all blocked
async function guard(ctx) { await ctx.route('**/*', r => /^https?:\/\/(127\.0\.0\.1|localhost)[:/]/.test(r.request().url()) ? r.continue() : r.abort()); }

// ---------- run ----------
const t0 = Date.now();
say(`Emulate Everything — автопроверка · ${new Date().toLocaleString('ru-RU')}`);
say('');
checkScripts(); say('');
const srv = await serve(); const base = `http://127.0.0.1:${srv.address().port}/`;
if (!NO_SHOTS) fs.rmSync(SHOTS, { recursive: true, force: true });
for (const [label, type, id] of BROWSERS) {
  let browser;
  const opts = id !== 'chromium' ? {} : process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : process.env.EE_CHROME === 'system' ? { channel: 'chrome' } : {};
  try { browser = await type.launch(opts); }
  catch (e) { skipped.push(label); say(`⚠︎ ${label}: не проверен — браузер для проверки не установлен (не скачался). Попробовать скачать снова: ./run.sh --get-webkit`); say(''); continue; }
  try {
    const ctx = await browser.newContext(); await guard(ctx);
    await ctx.addInitScript(() => { try { localStorage.setItem('ee-autocover', 'off'); localStorage.setItem('ee-safari-note', '1'); } catch (e) {} });
    await checkFiles(ctx, base, label); await ctx.close(); say('');
    await checkScreens(browser, base, label, id); say('');
  } catch (e) { fail(`${label}: проверка оборвалась — ${e.message.split('\n')[0]}`); say(''); }
  await browser.close();
}
srv.close();
const checked = BROWSERS.length - skipped.length;
say(problems ? `ИТОГ: есть проблемы — ${problems}. Напишите Claude «посмотри результаты».`
  : !checked ? 'ИТОГ: проверить в браузерах не получилось — ни один не установлен. Напишите Claude «посмотри результаты».'
  : `ИТОГ: всё в порядке (${Math.round((Date.now() - t0) / 1000)} с)` + (skipped.length ? ` · не проверено: ${skipped.join(', ')}` : '') + '.');
fs.writeFileSync(path.join(HERE, 'last-run.txt'), out.join('\n') + '\n');
process.exit(problems || !checked ? 1 : 0);
