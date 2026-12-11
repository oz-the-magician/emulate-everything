# Emulate Everything

**Drop a file in — it opens in one window.** A free emulator for old consoles, DOS and programs that won't run on your computer anymore. One interface for everything: a library of your files, covers, saves, keyboard and gamepad controls.

*Beta 0.1. The interface is currently in Russian. [Русская версия — ниже](#emulate-everything-ru).*

---

## What it runs

**In the browser (web version)** — on a computer, phone or tablet, nothing to install:

| Family | Systems |
|---|---|
| Nintendo | NES / Famicom (Dendy), Super Nintendo, Nintendo 64, Game Boy, Game Boy Color, Game Boy Advance |
| Sega | Master System, Game Gear, Mega Drive / Genesis, 32X, Sega CD / Mega-CD |
| Sony | PlayStation |
| Atari | 2600, 7800, Lynx |
| Other | PC Engine / TurboGrafx-16, Neo Geo Pocket / Color, WonderSwan / Color, ColecoVision |
| PC | DOS games and programs |

**In the desktop app (macOS for now)** — everything above, plus:

- PlayStation 2 and PSP, inside the app's own window;
- Windows programs and games (via Wine), including DirectX 10/11;
- Mac programs and old Mac “wrapper” apps.

Files can be dropped as they are or in zip, RAR and 7z archives — the app looks inside and picks the right engine itself. The **What works** page («Что работает») in the app lists formats and known limits for every system.

## Your files stay yours

- **Files never leave your device.** The web version keeps the library in your browser; the app keeps it in `Documents/Emulate Everything`.
- **No games, BIOS files or links to them are included.** Bring files you legally own. Some systems need a BIOS dump from your own console (Sega CD, Lynx, PlayStation 2).
- The app does not circumvent copy protection. If a disc is protected, it says so honestly.
- Automatic cover search (can be turned off in Settings) sends only the file's title to GitHub, never the file itself.
- Nintendo GameCube, Wii, DS and newer, and PlayStation 3 and newer are deliberately not supported.

## Using it

**Web version:** the public link will appear here when the repository is published. Chrome, Edge and Firefox work best. Safari may erase site data after a week without visits — use **Settings → Storage → Save to file** («Настройки → Место → Сохранить в файл») to keep a copy of your library.

**Desktop app (macOS, Apple Silicon M1 and newer):** installation instructions are coming soon. Windows programs need Rosetta 2 (macOS offers to install it the first time).

**Controls:** keyboard by default; every file has its own key line under the cover, and any key can be reassigned. Gamepads work too (tested with 8BitDo Pro 2).

## Found a problem?

Use **Report a problem** («Сообщить о проблеме») in the app (home page, Settings or any error message). It shows exactly what will be sent — app version, browser, last log lines — and opens a GitHub issue or copies the report. No e-mail, no files.

## For developers

```
python3 serve.py          # web version at http://localhost:8000
cd tests && ./run.sh      # automatic checks (recognition of 32 tricky files, every screen in both themes)
```

The desktop app is a [Tauri 2](https://tauri.app) shell in `desktop/` around the same pages. Engine binaries for the app (PS2, PSP, Wine) are not stored in the repository.

## License

Emulate Everything is free software under the **GNU General Public License v3.0** — see [LICENSE](LICENSE). You may use, change and share it, also commercially, as long as what you share stays open under the same license.

**Important:** three of the bundled console engines — **Snes9x** (SNES), **Genesis Plus GX** and **PicoDrive** (Sega) — allow **non-commercial use only**. Anyone who wants to sell a product based on this project must remove or replace them.

### Third-party components

| Component | Used for | License |
|---|---|---|
| [EmulatorJS](https://github.com/EmulatorJS/EmulatorJS) 4.2.3 | browser console player | GPL-3.0 |
| [FCEUmm](https://github.com/libretro/libretro-fceumm) | NES | GPL-2.0 |
| [Snes9x](https://github.com/libretro/snes9x) | SNES | **non-commercial** |
| [Mupen64Plus-Next](https://github.com/libretro/mupen64plus-libretro-nx) | Nintendo 64 | GPL |
| [Gambatte](https://github.com/libretro/gambatte-libretro) | Game Boy / Color | GPL-2.0 |
| [mGBA](https://github.com/libretro/mgba) | Game Boy Advance | MPL-2.0 |
| [Genesis Plus GX](https://github.com/libretro/Genesis-Plus-GX) | Mega Drive, Master System, Game Gear, Sega CD | **non-commercial** |
| [PicoDrive](https://github.com/libretro/picodrive) | 32X | **non-commercial** (MAME-style) |
| [PCSX ReARMed](https://github.com/libretro/pcsx_rearmed) | PlayStation | GPL-2.0 |
| [Stella 2014](https://github.com/libretro/stella2014-libretro) | Atari 2600 | GPL-2.0 |
| [ProSystem](https://github.com/libretro/prosystem-libretro) | Atari 7800 | GPL-2.0 |
| [Handy](https://github.com/libretro/libretro-handy) | Atari Lynx | zlib |
| [Beetle PCE Fast](https://github.com/libretro/beetle-pce-fast-libretro) | PC Engine | GPL-2.0 |
| [Beetle NeoPop](https://github.com/libretro/beetle-ngp-libretro) | Neo Geo Pocket | GPL-2.0 |
| [Beetle Cygne](https://github.com/libretro/beetle-wswan-libretro) | WonderSwan | GPL-2.0 |
| [Gearcoleco](https://github.com/drhelius/Gearcoleco) | ColecoVision | GPL-3.0 |
| [js-dos](https://github.com/caiiiycuk/js-dos) 8 (DOSBox / DOSBox-X) | DOS | GPL-2.0 |
| [PPSSPP](https://github.com/hrydgard/ppsspp) | PSP (app) | GPL-2.0 or later |
| [PCEE2](https://github.com/WizzardSK/pcee2-libretro) (PCSX2) | PlayStation 2 (app) | GPL-3.0 (as PCSX2) |
| [Play!](https://github.com/jpd002/Play-) | PlayStation 2, alternative engine (app) | BSD-2-Clause |
| [Wine](https://www.winehq.org) (Gcenx build + own `winemac` build) | Windows programs (app) | LGPL-2.1 or later |
| [DXMT](https://github.com/3Shain/dxmt) | DirectX 10/11 → Metal (app) | LGPL-2.1 |
| [cnc-ddraw](https://github.com/FunkyFr3sh/cnc-ddraw) | stretching old DirectDraw games (app) | MIT |
| [innoextract](https://github.com/dscharrer/innoextract) | unpacking Inno Setup installers (app) | zlib |
| [7-Zip](https://github.com/ip7z/7zip) | unpacking RAR / 7z / zip archives, including solid RAR (Mac and Windows apps) | LGPL-2.1+ with the unRAR restriction (unpacking only) |
| [otvdm / winevdm](https://github.com/otya128/winevdm) | Windows 3.1 (16-bit) programs (Windows app) | GPL-2.0 |
| [Locale Emulator](https://github.com/xupefei/Locale-Emulator) | another country's Windows for one program (Windows app) | LGPL-3.0 |
| [DxWrapper](https://github.com/elishacloud/dxwrapper) | old Direct3D 1–8 games → Direct3D 9 (Windows app) | zlib (some parts under other open licenses, see its License.txt) |
| Microsoft Visual C++ runtime (`vcruntime140.dll`, 32-bit) | needed by otvdm (Windows app) | Microsoft Visual C++ Redistributable terms |
| [Tauri](https://tauri.app) | desktop app shell | MIT / Apache-2.0 |
| [libarchive.js](https://github.com/nika-begiashvili/libarchivejs) | RAR / 7z archives | MIT (libarchive: BSD) |
| [JSZip](https://github.com/Stuk/jszip) 3.10.1 | zip archives | MIT (dual MIT / GPL-3.0) |
| [Lucide](https://lucide.dev) | icons (system icons are our own, drawn in Lucide style) | ISC |
| [Onest](https://fonts.google.com/specimen/Onest) | font | SIL Open Font License 1.1 |
| [libretro-thumbnails](https://github.com/libretro-thumbnails) | cover pictures, downloaded on request | owned by their respective publishers; used for identification only |

Licenses of the libretro cores follow the [libretro license list](https://docs.libretro.com/development/licenses/). Console and game names are trademarks of their owners; this project is not affiliated with or endorsed by any of them.

---

<a id="emulate-everything-ru"></a>

# Emulate Everything (RU)

**Перетащите файл — он откроется в одном окне.** Бесплатный эмулятор старых приставок, DOS и программ, которые больше не запускаются на вашем компьютере. Один интерфейс для всего: библиотека ваших файлов, обложки, сохранения, управление с клавиатуры и геймпада.

*Бета 0.1.*

## Что запускается

**В браузере (веб-версия)** — на компьютере, телефоне или планшете, ничего не нужно устанавливать:

| Семейство | Системы |
|---|---|
| Nintendo | NES / Famicom (Денди), Super Nintendo, Nintendo 64, Game Boy, Game Boy Color, Game Boy Advance |
| Sega | Master System, Game Gear, Mega Drive / Genesis, 32X, Sega CD / Mega-CD |
| Sony | PlayStation |
| Atari | 2600, 7800, Lynx |
| Другие | PC Engine / TurboGrafx-16, Neo Geo Pocket / Color, WonderSwan / Color, ColecoVision |
| Компьютер | игры и программы для DOS |

**В приложении для компьютера (пока macOS)** — всё перечисленное, а также:

- PlayStation 2 и PSP прямо в окне приложения;
- программы и игры для Windows (через Wine), в том числе с DirectX 10/11;
- программы для Mac и старые Mac-«обёртки».

Файлы можно бросать как есть или в архивах zip, RAR и 7z — приложение само заглянет внутрь и выберет нужный движок. На странице **«Что работает»** в приложении — форматы и известные ограничения для каждой системы.

## Ваши файлы остаются вашими

- **Файлы не покидают устройство.** Веб-версия хранит библиотеку в браузере, приложение — в папке `Документы/Emulate Everything`.
- **Игр, BIOS и ссылок на них здесь нет.** Используйте файлы, которыми владеете законно. Некоторым системам нужен BIOS с вашей собственной приставки (Sega CD, Lynx, PlayStation 2).
- Приложение не обходит защиту от копирования. Если диск защищён, оно честно об этом скажет.
- Автопоиск обложек (выключается в Настройках) отправляет на GitHub только название файла, сам файл — никогда.
- Nintendo GameCube, Wii, DS и новее, а также PlayStation 3 и новее сознательно не поддерживаются.

## Как пользоваться

**Веб-версия:** открытая ссылка появится здесь после публикации репозитория. Лучше всего работают Chrome, Edge и Firefox. Safari может стереть данные сайта, если неделю не заходить, — сохраняйте копию библиотеки: **Настройки → Место → Сохранить в файл**.

**Приложение (macOS, Apple Silicon M1 и новее):** инструкция по установке скоро появится. Для программ Windows нужен Rosetta 2 (macOS сама предложит его установить при первом запуске).

**Управление:** по умолчанию клавиатура; у каждого файла под обложкой своя линия клавиш, любую можно переназначить. Геймпады тоже работают (проверено на 8BitDo Pro 2).

## Нашли ошибку?

Нажмите **«Сообщить о проблеме»** в приложении (на главной, в Настройках или в любом сообщении об ошибке). Окно покажет всё, что будет отправлено, — версию, браузер, последние строки журнала — и откроет заявку на GitHub или скопирует отчёт. Без почты и без файлов.

## Для разработчиков

```
python3 serve.py          # веб-версия на http://localhost:8000
cd tests && ./run.sh      # автопроверки (распознавание 32 каверзных файлов, все экраны в обеих темах)
```

Приложение — оболочка на [Tauri 2](https://tauri.app) в папке `desktop/` вокруг тех же страниц. Движки приложения (PS2, PSP, Wine) в репозитории не хранятся.

## Лицензия

Emulate Everything — свободная программа под лицензией **GNU General Public License v3.0** (см. [LICENSE](LICENSE)). Её можно использовать, менять и распространять, в том числе за деньги, если то, что вы распространяете, остаётся открытым под той же лицензией.

**Важно:** три встроенных движка — **Snes9x** (SNES), **Genesis Plus GX** и **PicoDrive** (Sega) — разрешают **только некоммерческое использование**. Тот, кто захочет продавать продукт на основе этого проекта, обязан их убрать или заменить.

Полный список сторонних компонентов и их лицензий — в английской части выше (раздел *Third-party components*). Названия приставок и игр — товарные знаки их владельцев; проект с ними не связан и ими не одобрен.
