// The TSF DLL runs inside host applications. Do not install a process-wide
// exception filter: it could outlive this unloadable module.
#include <windows.h>
#include "globals.h"

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID) {
  if (reason == DLL_PROCESS_ATTACH)
    set_module_instance(instance);
  return TRUE;
}
