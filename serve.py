# Local server for Emulate Everything: like `python3 -m http.server`, plus the headers
# some engines need (cross-origin isolation) and no caching.
# Run from this folder: python3 serve.py   — stop with Control + C.
# python3 serve.py --pages  — like GitHub Pages: without the cross-origin headers (to test the real site).
import http.server, os, socket, subprocess, sys
PAGES = "--pages" in sys.argv
os.chdir(os.path.dirname(os.path.abspath(__file__)))

class H(http.server.SimpleHTTPRequestHandler):
    def end_headers(self):
        if not PAGES:
            self.send_header("Cross-Origin-Opener-Policy", "same-origin")
            self.send_header("Cross-Origin-Embedder-Policy", "credentialless")
        self.send_header("Cache-Control", "no-store")
        super().end_headers()

def wifi_ip():
    # On a Mac ask the Wi-Fi / Ethernet interfaces directly, so a VPN address is not picked
    for iface in ("en0", "en1"):
        try:
            ip = subprocess.run(["ipconfig", "getifaddr", iface], capture_output=True, text=True, timeout=2).stdout.strip()
            if ip: return ip
        except Exception: pass
    try:
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.connect(("10.255.255.255", 1)); ip = s.getsockname()[0]; s.close(); return ip
    except Exception: return None

ip = wifi_ip()
print("Emulate Everything: http://localhost:8000" + ("  (режим «как на GitHub Pages», без особых заголовков)" if PAGES else ""))
print("Телефон (та же Wi-Fi сеть): " + ("http://%s:8000" % ip if ip else "адрес не найден — проверьте Wi-Fi"))
print("Остановить: Control + C")
http.server.ThreadingHTTPServer(("", 8000), H).serve_forever()
