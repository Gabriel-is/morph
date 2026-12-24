// Ask the macOS kernel whether processes are sandboxed (tests/e2e/30-sandbox).
// Usage: sandbox_check <path> <pid>...
// Prints one line per pid: <pid> <sandboxed 0|1> <may read path 0|1>
#include <stdio.h>
#include <stdlib.h>
#include <sys/types.h>

// From libsystem_sandbox; Apple ships no public header for it.
extern int sandbox_check(pid_t pid, const char *operation, int type, ...);
enum { FILTER_NONE = 0, FILTER_PATH = 1, NO_REPORT = 0x40000000 };

int main(int argc, char **argv) {
  for (int i = 2; i < argc; i++) {
    pid_t pid = (pid_t)atoi(argv[i]);
    int boxed = sandbox_check(pid, NULL, FILTER_NONE);
    int denied = sandbox_check(pid, "file-read-data", FILTER_PATH | NO_REPORT, argv[1]);
    if (boxed < 0 || denied < 0) {
      perror("sandbox_check");
      return 1;
    }
    printf("%d %d %d\n", pid, boxed, denied == 0);
  }
  return 0;
}
