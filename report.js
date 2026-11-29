// «Сообщить о проблеме» — one window for every screen (index, player, core-player).
// Nothing is sent by itself: the person sees everything that goes with the text, then opens a ready GitHub issue
// or copies the report. No e-mail, no names, no files; the home folder in paths becomes «~».
// A page tells what is on screen through REPORT.ctx = () => ({ title, name, sys }); any element with data-report opens the window
// (data-where says where it was pressed).
const REPORT = (() => {
  const REPO = 'https://github.com/oz-the-magician/emulate-everything';
  const URL_MAX = 7000;          // GitHub refuses very long links; the log is trimmed to fit, «Скопировать» keeps it whole
  const LINES = 40;              // last log lines that go with a report
  const KEEP = 'ee-lastlog';     // web: the game screen leaves its last log lines here, so a report from the home screen has them
  const IN_APP = !!(window.__TAURI__ && window.__TAURI__.core);
  const esc = s => String(s == null ? '' : s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
  const icon = (n, s = 18) => typeof ic === 'function' ? ic(n, s) : '';
  const ver = () => typeof APP_VERSION !== 'undefined' ? APP_VERSION : '?';

  function env() {
    const ua = navigator.userAgent, m = re => (ua.match(re) || [])[1];
    const ipad = /iPad/.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1);
    const ios = m(/OS (\d+(?:_\d+)?) like Mac/);
    const os = /iPhone/.test(ua) ? 'iPhone' + (ios ? ', iOS ' + ios.replace('_', '.') : '')
      : ipad ? 'iPad' + (ios ? ', iPadOS ' + ios.replace('_', '.') : '')
      : /Android/.test(ua) ? 'Android ' + (m(/Android ([\d.]+)/) || '')
      : /Mac OS X/.test(ua) ? 'macOS' : /Windows/.test(ua) ? 'Windows' : /CrOS/.test(ua) ? 'ChromeOS' : /Linux/.test(ua) ? 'Linux' : 'не узнали';
    const browser = IN_APP ? 'встроенный (WebKit)'
      : m(/Edg\/(\d+)/) ? 'Edge ' + m(/Edg\/(\d+)/) : m(/OPR\/(\d+)/) ? 'Opera ' + m(/OPR\/(\d+)/)
      : m(/(?:Firefox|FxiOS)\/(\d+)/) ? 'Firefox ' + m(/(?:Firefox|FxiOS)\/(\d+)/)
      : m(/(?:Chrome|CriOS)\/(\d+)/) ? 'Chrome ' + m(/(?:Chrome|CriOS)\/(\d+)/)
      : /Safari/.test(ua) ? 'Safari ' + (m(/Version\/([\d.]+)/) || '') : 'не узнали';
    return { where: IN_APP ? 'приложение' : 'веб-версия', browser: browser.trim(), os: os.trim(), screen: innerWidth + '×' + innerHeight };
  }

  // Last lines of the log: the app's engine-log.txt; in the browser the game screen's own log (or what it left behind)
  async function logTail() {
    if (IN_APP) {
      try { return (await window.__TAURI__.core.invoke('read_text', { rel: 'engine-log.txt' })).split('\n').filter(l => l.trim()).slice(-LINES); }
      catch (e) { return []; }
    }
    if (typeof DLOG !== 'undefined' && DLOG.length) return DLOG.slice(-LINES);
    try { const s = JSON.parse(localStorage.getItem(KEEP) || 'null'); if (s && Date.now() - s.t < 6 * 3600e3) return s.lines.slice(-LINES); } catch (e) {}
    return [];
  }
  let keepTm = 0;
  function keep(lines) {      // called by the game screen on every log line; written at most twice a second
    clearTimeout(keepTm);
    keepTm = setTimeout(() => { try { localStorage.setItem(KEEP, JSON.stringify({ t: Date.now(), lines: lines.slice(-LINES) })); } catch (e) {} }, 500);
  }

  // Privacy: the account name inside paths (Mac, Windows, Wine) and anything that looks like an e-mail never leave
  const reEsc = s => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  function scrub(s, hide) {
    s = String(s)
      .replace(/\/Users\/[^/\s"']+/g, '~').replace(/\/home\/[^/\s"']+/g, '~')
      .replace(/([A-Za-z]:[\\/]+users[\\/]+)[^\\/\s"']+/gi, '$1user').replace(/(drive_c\/users\/)[^/\s"']+/gi, '$1user')
      .replace(/[\w.+-]+@[\w-]+\.[\w.-]+/g, '[почта]');
    for (const h of hide) if (h && h.length > 1) s = s.replace(new RegExp(reEsc(h), 'gi'), '(файл)');
    return s;
  }

  let st = null;   // what the open window holds
  function hideList() {
    if (st.withFile || !st.ctx) return [];
    const c = st.ctx, base = c.name ? c.name.replace(/\.[^.]+$/, '') : '';
    return [c.name, base, c.title].filter(Boolean).sort((a, b) => b.length - a.length);   // longest first: «Mario.nes» before «Mario»
  }
  function build(forUrl) {
    const e = st.env, c = st.ctx, hide = hideList();
    const text = scrub(st.text.trim(), hide) || '(не описано)';
    const file = c && (c.title || c.name) ? (st.withFile ? (c.name || c.title) + (c.sys ? ' · ' + c.sys : '') : '(скрыто)' + (c.sys ? ' · ' + c.sys : '')) : '';
    const head = [`**Что случилось**`, text, '', `**Данные**`,
      `- Версия: бета ${ver()}`, `- Где: ${e.where}`, `- Браузер: ${e.browser}`, `- Система: ${e.os}`, `- Окно: ${e.screen}`,
      file && `- Файл: ${file}`, st.where && `- Где нажали: ${st.where}`].filter(x => x !== '' && x != null && x !== false);
    head.splice(2, 0, '');
    let log = st.log.map(l => scrub(l, hide).replace(/```/g, "'''"));
    const mk = (lines, cut) => head.join('\n') + (lines.length ? `\n\n**Журнал (последние строки${cut ? ', обрезан — полный текст через «Скопировать отчёт»' : ''})**\n\`\`\`text\n${lines.join('\n')}\n\`\`\`` : '\n\n*Журнал пуст.*');
    if (!forUrl) return mk(log, false);
    let body = mk(log, false), cut = false;
    while (log.length && issueUrl(body).length > URL_MAX) { log = log.slice(1); cut = true; body = mk(log, cut); }
    while (issueUrl(body).length > URL_MAX) body = body.slice(0, -200);   // a very long description
    return body;
  }
  function title() {
    const t = scrub(st.text.trim().split('\n')[0], hideList());
    return `[бета ${ver()}] ` + (t ? (t.length > 70 ? t.slice(0, 70) + '…' : t) : (st.where || 'Проблема'));
  }
  const issueUrl = body => `${REPO}/issues/new?title=${encodeURIComponent(title())}&body=${encodeURIComponent(body)}`;

  async function copy(text) {
    try { await navigator.clipboard.writeText(text); return true; } catch (e) {}
    const t = document.createElement('textarea'); t.value = text; t.style.cssText = 'position:fixed;opacity:0'; st.dlg.append(t); t.select();
    let ok = false; try { ok = document.execCommand('copy'); } catch (e) {} t.remove(); return ok;
  }
  async function openGit(url) {
    if (IN_APP) { try { await window.__TAURI__.core.invoke('open_report', { url }); return true; } catch (e) { return false; } }
    return !!window.open(url, '_blank', 'noopener');
  }

  function css() {
    if (document.getElementById('eeReportCss')) return;
    const s = document.createElement('style'); s.id = 'eeReportCss';
    // Own look from the palette, so the window is the same on the home, game and PSP/PS2 screens
    s.textContent = `
#eeReport{box-sizing:border-box;width:min(580px,calc(100vw - 32px));max-height:calc(100vh - 32px);overflow:auto;padding:28px;margin:auto;
  background:var(--surface);color:var(--ink);border:1px solid var(--line);border-radius:var(--radius-xl,28px);box-shadow:var(--shadow-overlay);
  font:400 14px/1.45 Onest,system-ui,sans-serif;cursor:default;text-align:left}
#eeReport::backdrop{background:var(--scrim);-webkit-backdrop-filter:blur(4px);backdrop-filter:blur(4px)}
#eeReport h2{margin:0 0 6px;font-size:24px;font-weight:400;line-height:1.2}
#eeReport .rp-sub,#eeReport .rp-note{margin:0;color:var(--muted);font-size:13px}
#eeReport .rp-l{display:block;margin:18px 0 6px;font-weight:500}
#eeReport textarea{box-sizing:border-box;width:100%;min-height:104px;resize:vertical;padding:12px 14px;border-radius:var(--radius-md,14px);
  border:1px solid var(--line-strong);background:var(--fill);color:var(--ink);font:inherit}
#eeReport textarea::placeholder{color:var(--muted)}
#eeReport .rp-data{margin:16px 0 0;padding:14px 16px;border-radius:var(--radius-md,14px);background:var(--panel);border:1px solid var(--line);display:flex;flex-direction:column;gap:8px}
#eeReport .rp-data .rp-h{font-weight:500;font-size:13px}
#eeReport dl{display:grid;grid-template-columns:auto 1fr;gap:4px 16px;margin:0;font-size:13px}
#eeReport dt{color:var(--muted)} #eeReport dd{margin:0;overflow-wrap:anywhere}
#eeReport label.rp-chk{display:flex;gap:8px;align-items:flex-start;font-size:13px;cursor:pointer}
#eeReport label.rp-chk input{width:16px;height:16px;margin:1px 0 0;accent-color:var(--copper-ink);flex:none}
#eeReport label.rp-chk b{font-weight:500;overflow-wrap:anywhere}
#eeReport details{font-size:13px} #eeReport summary{cursor:pointer;color:var(--ink-soft)}
#eeReport pre{margin:8px 0 0;max-height:180px;overflow:auto;padding:10px 12px;border-radius:var(--radius-sm,8px);background:var(--bg);border:1px solid var(--line);
  font:400 11px/1.5 ui-monospace,Menlo,monospace;white-space:pre-wrap;overflow-wrap:anywhere;color:var(--ink-soft)}
#eeReport .rp-row{display:flex;gap:10px;flex-wrap:wrap;margin:20px 0 10px}
#eeReport .rp-row button{display:inline-flex;align-items:center;justify-content:center;gap:8px;min-height:var(--control-md,44px);padding:0 18px;
  border-radius:var(--radius-pill,999px);border:1px solid var(--line-strong);background:var(--fill);color:var(--ink);font:500 14px Onest,system-ui,sans-serif;cursor:pointer;
  transition:transform .12s ease,background-color .15s ease}
#eeReport .rp-row button:hover{background:var(--fill-hover);filter:none}
#eeReport .rp-row button:active{transform:scale(.96)}
#eeReport .rp-row button.rp-pri{background:var(--copper);border-color:var(--copper);color:var(--on-copper)}
#eeReport .rp-row button.rp-pri:hover{background:var(--copper-hover)}
#eeReport .rp-row .rp-x{margin-left:auto}
#eeReport .rp-done{color:var(--success)}
a[data-report]{color:inherit;text-decoration:underline;text-underline-offset:3px;cursor:pointer}
@media (max-width:520px){#eeReport{padding:22px}#eeReport .rp-row button{flex:1 1 100%}#eeReport .rp-row .rp-x{margin-left:0}}`;
    document.head.append(s);
  }

  function renderData() {
    const e = st.env, c = st.ctx, d = st.dlg.querySelector('.rp-data'), hide = hideList();
    d.innerHTML = `<span class="rp-h">Вместе с&nbsp;описанием уйдёт:</span>
      <dl><dt>Версия</dt><dd>бета ${esc(ver())}</dd><dt>Где</dt><dd>${esc(e.where)}</dd><dt>Браузер</dt><dd>${esc(e.browser)}</dd>
        <dt>Система</dt><dd>${esc(e.os)}, окно ${esc(e.screen)}</dd>${st.where ? `<dt>Где нажали</dt><dd>${esc(st.where)}</dd>` : ''}</dl>
      ${c && (c.title || c.name) ? `<label class="rp-chk"><input type="checkbox" id="rpFile" ${st.withFile ? 'checked' : ''}><span>Название файла: <b>${esc(c.name || c.title)}</b>${c.sys ? ' · ' + esc(c.sys) : ''}<br><span style="color:var(--muted)">Снимите галочку&nbsp;— название уберём и&nbsp;из&nbsp;журнала.</span></span></label>` : ''}
      <details><summary>${st.log.length ? 'Журнал: последние ' + st.log.length + ' ' + (n => n % 10 === 1 && n % 100 !== 11 ? 'строка' : n % 10 >= 2 && n % 10 <= 4 && (n % 100 < 10 || n % 100 >= 20) ? 'строки' : 'строк')(st.log.length) : 'Журнал пуст'}</summary>${st.log.length ? `<pre>${esc(st.log.map(l => scrub(l, hide)).join('\n'))}</pre>` : ''}</details>`;
    const f = d.querySelector('#rpFile'); if (f) f.onchange = () => { st.withFile = f.checked; const o = d.querySelector('details').open; renderData(); d.querySelector('details').open = o; };
  }

  async function open(opts = {}) {
    css();
    let ctx = opts.ctx; if (!ctx && typeof REPORT.ctx === 'function') { try { ctx = REPORT.ctx(); } catch (e) {} }
    let d = document.getElementById('eeReport');
    if (!d) { d = document.createElement('dialog'); d.id = 'eeReport'; document.body.append(d); }
    st = { dlg: d, ctx: ctx || null, where: opts.where || '', withFile: true, text: '', env: env(), log: await logTail() };
    d.innerHTML = `<h2>Сообщить о&nbsp;проблеме</h2>
      <p class="rp-sub">Опишите, что случилось. Почта, имя и&nbsp;сами файлы не&nbsp;отправляются, путь к&nbsp;вашей папке заменён на&nbsp;«~».</p>
      <label class="rp-l" for="rpText">Что случилось?</label>
      <textarea id="rpText" placeholder="Например: нажал «Запустить», звук есть, а&nbsp;картинки нет"></textarea>
      <div class="rp-data"></div>
      <div class="rp-row"><button type="button" class="rp-pri" id="rpGit">${icon('external-link')}Открыть на&nbsp;GitHub</button>
        <button type="button" id="rpCopy">${icon('copy')}Скопировать отчёт</button><button type="button" class="rp-x" id="rpClose">Закрыть</button></div>
      <p class="rp-note" id="rpNote">Для&nbsp;заявки на&nbsp;GitHub нужна учётная запись. Если страница не&nbsp;открывается&nbsp;— скопируйте отчёт и&nbsp;пришлите автору.</p>`;
    renderData();
    const t = d.querySelector('#rpText'), note = d.querySelector('#rpNote');
    t.oninput = () => { st.text = t.value; };
    const say = (html, ok) => { note.innerHTML = html; note.classList.toggle('rp-done', !!ok); };
    d.querySelector('#rpCopy').onclick = async () => {
      const ok = await copy(build(false)); const b = d.querySelector('#rpCopy');
      if (ok) { b.innerHTML = icon('check') + 'Скопировано'; setTimeout(() => b.isConnected && (b.innerHTML = icon('copy') + 'Скопировать отчёт'), 2500); say('Отчёт скопирован&nbsp;— вставьте его в&nbsp;письмо или&nbsp;сообщение автору.', true); }
      else say('Не&nbsp;получилось скопировать. Выделите текст журнала выше вручную.');
    };
    d.querySelector('#rpGit').onclick = async () => {
      if (!(await openGit(issueUrl(build(true))))) say('Не&nbsp;получилось открыть браузер. Нажмите «Скопировать отчёт» и&nbsp;пришлите его автору.');
      else say('Открыли страницу новой заявки в&nbsp;браузере&nbsp;— проверьте текст и&nbsp;нажмите там «Create».', true);
    };
    d.querySelector('#rpClose').onclick = () => d.close();
    if (!d.open) d.showModal();
    t.focus();
  }

  // Keys typed in the window belong to the window: game screens catch every key (and cancel it) for the engine
  ['keydown', 'keyup', 'keypress'].forEach(k => addEventListener(k, e => {
    const d = document.getElementById('eeReport');
    if (d && d.open && d.contains(e.target)) e.stopImmediatePropagation();
  }, true));
  document.addEventListener('click', e => {
    const a = e.target.closest && e.target.closest('[data-report]');
    if (!a) return; e.preventDefault(); open({ where: a.dataset.where || '' });
  });

  css();   // links «Сообщить о проблеме» need their look before the window is ever opened
  return { open, keep, ctx: null };
})();
