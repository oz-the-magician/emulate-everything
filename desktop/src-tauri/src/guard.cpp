// Guard between our app and an engine written in C++ (Play!, PCEE2, PPSSPP).
// When such an engine hits a problem it may "throw" an error. If that error reached our own
// (Rust) code, the whole app would be closed on the spot. Here it is caught instead, and its
// text is handed back, so the app can say "the game didn't start: <reason>".
#include <cstdio>
#include <exception>

extern "C" int ee_guard_void(void (*f)(), char *err, unsigned long n) {
  try { f(); return 0; }
  catch (const std::exception &e) { std::snprintf(err, n, "%s", e.what()); return 1; }
  catch (...) { std::snprintf(err, n, "неизвестная ошибка внутри движка"); return 1; }
}

extern "C" int ee_guard_load(bool (*f)(const void *), const void *game, bool *ok, char *err, unsigned long n) {
  try { *ok = f(game); return 0; }
  catch (const std::exception &e) { std::snprintf(err, n, "%s", e.what()); return 1; }
  catch (...) { std::snprintf(err, n, "неизвестная ошибка внутри движка"); return 1; }
}
