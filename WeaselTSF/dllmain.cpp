// The TSF DLL runs inside host applications. Do not install a process-wide
// exception filter: it could outlive this unloadable module.
#include <windows.h>
#include "Globals.h"

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID) {
  if (reason == DLL_PROCESS_ATTACH)
    g_hInst = instance;
  return TRUE;
}
