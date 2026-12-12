#!/bin/bash
# Emulate Everything — automatic checks.
#   cd ~/Projects/emulate-everything-app/code/tests && ./run.sh
# The first run installs the checking tool (Playwright with Chrome and WebKit, ~250 MB) — only once.
# Options: ./run.sh --chromium   or   ./run.sh --webkit   (one browser),   ./run.sh --no-shots   (no screenshots),
#          ./run.sh --get-webkit   (try downloading WebKit again after a failed download)
cd "$(dirname "$0")" || exit 1
# everything shown here is also kept in run-output.txt, so Claude can read what happened
exec > >(tee run-output.txt) 2>&1
if ! command -v node >/dev/null 2>&1; then
  echo "Нужен Node.js (он же нужен для сборки приложения). Установите с https://nodejs.org и запустите снова."
  exit 1
fi
NODE_MAJOR=$(node -p 'process.versions.node.split(".")[0]')
if [ "$NODE_MAJOR" -lt 18 ]; then
  echo "Node.js слишком старый ($(node -v)), нужен 18 или новее: https://nodejs.org"
  exit 1
fi
if [ ! -d node_modules/playwright ]; then
  echo "Первый запуск: ставлю инструмент проверки (около 250 МБ, один раз)…"
  npm install --no-fund --no-audit --loglevel=error || exit 1
fi
# Chrome: the one already on this Mac, if there is one (nothing to download). WebKit has to be downloaded once.
export PLAYWRIGHT_DOWNLOAD_CONNECTION_TIMEOUT=180000   # slow connections: wait up to 3 minutes instead of 30 s
WANT="webkit"
if [ -d "/Applications/Google Chrome.app" ] || [ -d "$HOME/Applications/Google Chrome.app" ]; then export EE_CHROME=system; else WANT="chromium webkit"; fi
# a failed download is not retried on every run (it can take ~10 minutes): only with ./run.sh --get-webkit
if [ -f .download-failed ] && [[ " $* " != *" --get-webkit "* ]]; then
  echo "⚠︎ WebKit в прошлый раз не скачался — пропускаю. Попробовать снова: ./run.sh --get-webkit (лучше с выключенным VPN)."
  echo
elif npx --no-install playwright install $WANT; then
  rm -f .download-failed
else
  touch .download-failed
  echo
  echo "⚠︎ Не получилось скачать браузер для проверки ($WANT) — проверю тем, что есть."
  echo "  Возможно, мешает VPN или медленный интернет. Попробовать снова: ./run.sh --get-webkit"
  echo
fi
echo
node run.mjs "$@"
