# Portable Weasel (x64)

This archive contains the same runtime binaries, bundled schemes and OpenCC
data as the installer. It targets native x64 Windows 10 1903 (build 18362) or
later; as with the installer, Windows 10 runtime compatibility still needs
live validation.

1. Uninstall any existing Weasel installation first. Extract the complete
   archive to a permanent, writable directory belonging to you.
2. Double-click `install.bat` as your ordinary Windows user. Approve the UAC
   prompt for TSF registration. Setup chooses the first recognized Chinese
   preferred language or the Windows UI language (Simplified Chinese/China
   if neither identifies a supported region). To select a region explicitly,
   run e.g. `install.bat --language singapore` in a command prompt. Valid
   regions are `hans`, `hant`, `hongkong`, `macau` and `singapore`.
3. The server starts after deployment. User dictionaries and settings are
   stored in `userdata/` alongside the executables. Open
   `weasel-config-ui.exe` to configure the input method.
4. To unregister, double-click `uninstall.bat` and approve UAC. Your
   `userdata/` directory and the extracted files are retained. Windows
   may need a restart to release previously loaded TSF DLLs.

The scripts invoke the existing configuration CLI. They do not modify PATH,
create Start menu shortcuts or register automatic startup; automatic update
checks are disabled. You may launch WeaselServer.exe manually after sign-in.

This is an **installer-free package, not a registry-free application**.
Windows still requires system TSF/COM registration and copies of the x86/x64
text-service DLLs in system directories. The portable and installed editions
use the same registration identity and must not be registered simultaneously.
The CLI refuses to replace or unregister a copy registered in another
directory. Before moving the extracted directory, unregister it from its
current location; then run install.bat from the new location. Keep the
directory writable and do not use a location shared with untrusted users.
