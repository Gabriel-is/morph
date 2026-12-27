// Print how many windows a process has, by macOS's own list (tests/e2e/33).
// Usage: windows <pid> counts them, windows <pid> seen only those a person can
// see; pid 0 is everyone's. The tiny ones AppKit keeps for itself don't count.
#include <CoreGraphics/CoreGraphics.h>
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
  int want = argc > 1 ? atoi(argv[1]) : 0, count = 0;
  int seen = argc > 2;
  CFArrayRef all = CGWindowListCopyWindowInfo(seen ? kCGWindowListOptionOnScreenOnly : kCGWindowListOptionAll, kCGNullWindowID);
  if (!all) return 1; // no window server to ask
  for (CFIndex i = 0; i < CFArrayGetCount(all); i++) {
    CFDictionaryRef w = CFArrayGetValueAtIndex(all, i);
    int pid = 0;
    CGRect r = CGRectZero;
    double alpha = 1;
    CFNumberGetValue(CFDictionaryGetValue(w, kCGWindowOwnerPID), kCFNumberIntType, &pid);
    CGRectMakeWithDictionaryRepresentation(CFDictionaryGetValue(w, kCGWindowBounds), &r);
    CFNumberGetValue(CFDictionaryGetValue(w, kCGWindowAlpha), kCFNumberDoubleType, &alpha);
    if (seen && alpha == 0) continue;
    if ((!want || pid == want) && r.size.width > 1 && r.size.height > 1) count++;
  }
  printf("%d\n", count);
  return 0;
}
