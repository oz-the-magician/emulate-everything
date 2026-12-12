# Automatic checks · Автопроверки

**English** · [Русский](#русский)

One command checks the web version before each release:

```
cd ~/Projects/emulate-everything-app/code/tests && ./run.sh
```

The first run installs the checking tool (Playwright with Chrome and WebKit, about 250 MB) — once. Nothing opens on screen; a run takes about a minute. Nothing goes to the internet: the site is served locally and every outside request is blocked.

**What is checked**

1. **Scripts of every page, read as one whole** — catches two pieces of code with the same name (this broke the project twice).
2. **Recognition of tricky files.** `fixtures.mjs` makes ~30 tiny fake files (no real games or BIOS): cartridges with right, wrong and missing extensions, zip / 7z-renamed-to-zip archives, DOS and Windows programs, a Mac `.app`, a Wine wrapper, PS1 / PS2 / PSP disc images, a password-protected zip, a picture and a PDF. Each goes through the same recognition the app uses; the result is a table «expected / got».
3. **Every screen** — home, library, file screen, Windows file, Settings, «What works», the report window, the console screen, the PSP/PS2 screen — in dark and light theme, on a computer and a phone. Any script error fails the run. Screenshots go to `tests/shots/`.

All of it runs twice: in **Chrome** and in **WebKit** (the engine of Safari and of the Mac app).

**Results:** printed in Terminal and saved to `tests/last-run.txt`. The last line is either «всё в порядке» or the number of problems. Options: `--chromium` / `--webkit` (one browser), `--no-shots`. Chrome already on the Mac is used as is; WebKit is downloaded once — if that fails (slow internet, VPN), runs go on in Chrome and `--get-webkit` tries the download again.

**Not covered** (Mac-app-only parts — check by hand, below): PSP / PS2 engines, Wine, the library folder in Documents.

**Adding a tricky file:** add a line to the list in `fixtures.mjs` with what the library and the console should decide.

### Manual check, 5 minutes

1. Web: `python3 serve.py` in the project folder → http://localhost:8000. Drop a NES or SNES game — it runs, keys work, pause and save work.
2. Web: drop a PS1 game (.cue + .bin in a zip) — it runs.
3. Web: drop a DOS game in a zip — it runs.
4. App (`cd desktop && npm run build`): a PSP or PS2 game starts, Esc pauses, «Выйти» returns to the file screen.
5. App: a Windows program (e.g. Notepad++ installer) installs and opens; «Закрыть принудительно» closes it.

---

## Русский

Одна команда проверяет веб-версию перед каждым выпуском:

```
cd ~/Projects/emulate-everything-app/code/tests && ./run.sh
```

Первый запуск ставит инструмент проверки (Playwright с Chrome и WebKit, около 250 МБ)&nbsp;— один раз. На&nbsp;экране ничего не&nbsp;открывается, проверка идёт около минуты. В&nbsp;интернет ничего не&nbsp;уходит: сайт отдаётся локально, любые внешние запросы закрыты.

**Что проверяется**

1. **Скрипты каждой страницы целиком**&nbsp;— ловит два куска кода с&nbsp;одинаковым именем (так проект ломался дважды).
2. **Узнавание каверзных файлов.** `fixtures.mjs` делает около 30 крошечных поддельных файлов (без настоящих игр и&nbsp;BIOS): ромы с&nbsp;правильным, чужим и&nbsp;без окончания, архивы zip и&nbsp;7z под&nbsp;видом zip, программы DOS и&nbsp;Windows, Mac-программа `.app`, обёртка Wine, образы PS1 / PS2 / PSP, zip с&nbsp;паролем, картинка и&nbsp;PDF. Каждый проходит то&nbsp;же узнавание, что в&nbsp;приложении; итог&nbsp;— таблица «ожидалось / получилось».
3. **Все экраны**&nbsp;— главная, библиотека, экран файла, Windows-файл, Настройки, «Что работает», окно отчёта, экран консоли, экран PSP/PS2&nbsp;— в&nbsp;тёмной и&nbsp;светлой теме, на&nbsp;компьютере и&nbsp;телефоне. Любая ошибка в&nbsp;коде страницы&nbsp;— провал. Снимки&nbsp;— в&nbsp;`tests/shots/`.

Всё это идёт дважды: в&nbsp;**Chrome** и&nbsp;в&nbsp;**WebKit** (движок Safari и&nbsp;приложения для&nbsp;Mac).

**Итог:** в&nbsp;Терминале и&nbsp;в&nbsp;файле `tests/last-run.txt`. Последняя строка&nbsp;— «всё в&nbsp;порядке» или число проблем; тогда напишите Claude «посмотри результаты». Ключи: `--chromium` / `--webkit` (один браузер), `--no-shots` (без снимков). Chrome берётся тот, что уже стоит на&nbsp;Mac; WebKit скачивается один раз&nbsp;— если не&nbsp;вышло (медленный интернет, VPN), проверка идёт в&nbsp;Chrome, а&nbsp;`--get-webkit` пробует скачать снова.

**Не покрывается** (только в&nbsp;приложении для&nbsp;Mac&nbsp;— проверяется руками, ниже): движки PSP / PS2, Wine, папка библиотеки в&nbsp;Документах.

**Добавить каверзный файл:** строка в&nbsp;списке в&nbsp;`fixtures.mjs`&nbsp;— что должны решить библиотека и&nbsp;консоль.

### Ручная проверка на&nbsp;5&nbsp;минут

1. Веб: `python3 serve.py` в&nbsp;папке проекта → http://localhost:8000. Бросьте игру NES или&nbsp;SNES&nbsp;— запускается, клавиши работают, пауза и&nbsp;сохранение работают.
2. Веб: бросьте игру PS1 (.cue + .bin в&nbsp;zip)&nbsp;— запускается.
3. Веб: бросьте DOS-игру в&nbsp;zip&nbsp;— запускается.
4. Приложение (`cd desktop && npm run build`): игра PSP или&nbsp;PS2 запускается, Esc&nbsp;— пауза, «Выйти» возвращает на&nbsp;экран файла.
5. Приложение: программа Windows (например, установщик Notepad++) ставится и&nbsp;открывается; «Закрыть принудительно» её закрывает.
