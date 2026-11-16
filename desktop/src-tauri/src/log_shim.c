// The engine's log function takes printf-style values ("%s", "%d" …). Rust can't read those
// directly, so this tiny C piece fills them in and hands the finished line back to Rust.
#include <stdarg.h>
#include <stdio.h>

extern void ee_log_line(unsigned level, const char *text);

void ee_core_log(unsigned level, const char *fmt, ...) {
  char buf[1024];
  va_list ap;
  va_start(ap, fmt);
  vsnprintf(buf, sizeof buf, fmt, ap);
  va_end(ap);
  ee_log_line(level, buf);
}
