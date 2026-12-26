# Build Weasel with Xmake

This branch uses Xmake for local builds and CI. From a clean checkout, no Git
submodules or manually staged librime SDK are required.

## Prerequisites

- Git and Xmake 3.1.3 or newer.
- MSVC Build Tools with Desktop C++ and a Windows SDK for each target
  architecture. Xmake locates the toolchain; no Developer Command Prompt is required.
- Stable Rust with Cargo. For cross-architecture developer builds, add the
  matching Rust target (`i686-pc-windows-msvc` or `aarch64-pc-windows-msvc`) and
  MSVC components. ATL and MFC are not required. The native SDK target is Windows 10 1903
  (WINVER/_WIN32_WINNT 0x0A00, NTDDI_WIN10_19H1).
- Inno Setup 7 (automatically downloaded for packaging if unavailable) and rustfmt (only for formatting). Xmake provisions the pinned LLVM toolchain for formatting and analysis on demand.

Xmake downloads WIL and WinSparkle and builds the librime SDK from the latest
`rabbit` branch of [kaitoulapin/librime](https://github.com/kaitoulapin/librime).
The resolved commit is used as the Xmake package version and cache key; the
C++ and Rust targets use the same headers, import library, DLL and OpenCC data.
Cargo downloads the pinned published `rime-api-xbuild` crate.
Installer/portable builds and CI share one resolved commit across all
architectures. To reproduce a known source snapshot, set
`WEASEL_LIBRIME_REVISION` to its full commit SHA before running Xmake. Boost.Serialization is used only by optional native compatibility tests, not by the application or installer.

## Local build

```powershell
xmake f -p windows -a x64 --toolchain=msvc -m release -y
xmake build
```

Targets stage the executables in `output/` (x86 applications in `output/Win32/`).
Use `-m debug` when configuring for development. Reconfigure with `xmake f -c` to resolve a fresh Rabbit HEAD snapshot. Generate a compilation database
with `xmake project -k compile_commands`; use `xmake clean` to clean build outputs.

Both modes use the static MSVC runtime and emit native PDBs. Debug disables
compiler and linker-time optimizations; Release uses speed optimization, LTO
for native components, and dead-code folding at final links. TSF sources are
compiled without LTO while their final link inherits it from IPC/UI archives.

```powershell
xmake lint
xmake lint --fix
xmake test --output-on-failure
xmake build weasel-config-test
xmake build weasel-config-ui-test
```

GoogleTest (the same release as librime) handles the native regression suite.
Run `xmake test -g native` for the native test targets and add `-v` to see
individual test cases and timing output.
Use `xmake run test-common --gtest_filter=Text.*` to filter within a suite.
Run `xmake test test-engine/native` to compare the Rust session adapter against
the original native librime calls using a disposable dictionary and all modifier masks.
It also compares status, composition, commits, candidate labels and snapshot ownership,
including resource release when a native visitor throws.
The configuration tests also compare deployed map/list traversal, bounded string
copies, session properties, and configuration cleanup after a visitor throws.
The owned runtime test verifies incremental deployment, option notifications,
shutdown, restart, and native session cleanup using the same isolated fixture.
It also exercises cross-session ASCII propagation, cached style synchronization,
and non-reusable IPC identities; a separate benchmark compares session lookup.
After packaging, reconfigure with `--tests=y` to restore the native test targets.
To configure without GoogleTest and the Boost compatibility oracle, pass `--tests=n`.
The system palette screenshot test is manual: pass an existing output directory
to `xmake run TestSystemTheme <directory>`. It is skipped in automated CI.
The isolated IPC response and lifecycle tests are enabled in Debug mode; run
`xmake test TestResponseParser/native` after configuring with `-m debug`.
The live installed-server IPC test remains manual and is not registered with
`xmake test`.

## C++ static analysis

The root `.clang-tidy` follows the [C++ Core Guidelines](https://isocpp.github.io/CppCoreGuidelines/CppCoreGuidelines),
including the snake_case naming recommendation (NL.10) and uppercase macros
(NL.9). Diagnostics are advisory during the native migration; formatting remains
checked separately by `xmake lint`. Do not automatically rename Windows COM
overrides, external ABI symbols or generated identifiers.

Formatting and analysis share the Xmake-managed LLVM 23.1.4 toolchain. It is
installed on demand, reused across commands, and not required for normal builds.

```powershell
xmake format
xmake tidy
xmake tidy weasel-engine-fixture
xmake tidy -f weasel-common/geometry.ccm weasel-common
```

The task uses Xmake's built-in `clang.tidy` checker with a separate Clang
configuration, compilation database and PCM files under `build/clang-tidy/`.
The normal MSVC configuration and artifacts remain independent. MSVC IFC files
cannot be consumed by Clang-Tidy. Defaults to the modernized `weasel-common`
archive; additional native static targets can be named explicitly. CXX-generated bridge
sources and headers are excluded from analysis; they are still compiled normally.

## Build script layout

The root `xmake.lua` defines the project and includes the component targets.
Supporting scripts are grouped by responsibility under `xmake/`:

- `packages.lua` and `packages/`: dependency registration, SDK packages and
  pinned Plum releases.
- `install/`: installer orchestration and bundled input data.
- `lint/`: formatting checks and fixes.
- `rust/`: Cargo targets and native Rust linkage.
- `version/`: project version and Cargo workspace version synchronization.
- `windows/`: architecture handling, ARM64X forwarder and DPI manifest.

The top-level `installer/` contains the Inno Setup source files, separate from
generated binaries and archives under `output/`.

System registration and portable setup live in `weasel-rs/weasel-platform/src/setup/`.
The top-level `weasel-rs-native/` contains private C++ bridges linked into Rust targets;
`weasel-rs-native/config-ui/` handles the candidate preview; the desktop color picker lives in `weasel-rs/weasel-platform/src/desktop_picker.rs`.
New component and test directories use kebab-case (e.g. `weasel-common/`).
Rust module directories follow their Rust identifiers (snake_case).

Rust sources remain under `weasel-rs/`. Xmake owns native compilation and Cargo links
the resulting static archives.

## Installer and portable archives

```powershell
xmake installer --arch=x64 --flavor=origin
xmake portable --arch=x64 --flavor=ice
# Build both distributions for the chosen architecture:
xmake installer --arch=x64 --flavor=all
xmake portable --arch=x64 --flavor=all
# Use a separately installed Inno Setup 7:
xmake installer --iscc=C:/tools/InnoSetup7
```

The default is x64 Ice. Specify x64 or arm64 with `--arch`; all packages
include the Rabbit frontend configuration and architecture-appropriate TSF
components. Origin restores the seven pinned original Rime schema packages,
without Rabbit's smart-quotes Lua script. Both bundles retain the Rabbit default of six candidates.
Ice bundles SHA-256-verified [Rime Ice 2026.06.30](https://github.com/iDvel/rime-ice/releases/tag/2026.06.30)
`full.zip`, omits Squirrel configuration and the mobile-only T9 nine-key
scheme and its Lua filter, sets `menu/page_size` to 6,
and adds Rabbit's smart-corner-quotes processor before the punctuator.
Neither package modifies the user's existing data during packaging. To switch bundles, uninstall the old installer-managed copy first (user data is retained); for portable copies use a clean extraction and retain userdata separately, rather than mixing two bundled schema sets.

Archives are written to `output/archives/` as
`weasel-<arch>-<version.commit>-<origin|ice>-installer.exe` or
`weasel-<arch>-<version.commit>-<origin|ice>-portable.7z`.
Debug symbols are shared between flavors of the same architecture.
Packaging uses Release binaries and disables test-only dependencies.

x64 requires native Windows 10 1903 (Build 18362) or later.
x86 remains a CI-only build target, since GPUI does not support that architecture.
ARM64 includes the x86 and x64 TSF implementations and ARM64X forwarder,
and requires Windows 11 24H2 or later (no ARM32 components).
Actual legacy Windows compatibility still requires real-machine validation.
See [portable installation and removal](README-PORTABLE.md).

The installer supports English, Simplified Chinese, Traditional Chinese,
Japanese and Korean. To select its own language explicitly use
`/LANG=en|zhcn|zhtw|ja|ko`; this is independent from the application's display
language.

For unattended installation use /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-.
The optional **Add Weasel to PATH** task is unchecked on a fresh installation.
Each upgrade shows the task again and inherits its last selection; deselecting
it removes only the path the installer previously added. It is available for
the standard Program Files installation directory, not arbitrary custom paths.
For unattended upgrades use `/MERGETASKS=addpath` to enable or
`/MERGETASKS=!addpath` to disable it without changing other tasks. Start a new
terminal to use `weasel-config.exe` and `rime-install.exe` by name.

Automatic update checks are selected by default on a fresh installation;
upgrades preserve the saved choice, including migrating the previous Inno DWORD to the REG_SZ format required by WinSparkle.
Existing saved input-region and user-directory preferences are preserved. On a
fresh install the region defaults to the first recognized Chinese preferred
language, then Windows display language, regional format or configured home
region, with Simplified Chinese (China) as the fallback. Interactive installers
offer the input region, user data directory, and application display language
on one page. A silent installer uses the same
default, and /PROFILE=hans|hant|hongkong|macau|singapore overrides it.
This does not change Windows display language or the Rime schema. If Windows
already groups Chinese input under another region of the same script and the
requested region is absent, adjust the preferred language in Windows Settings
first; the installer refuses to silently canonicalize the selection.
The user directory defaults to `%APPDATA%\Rime`, and display language defaults
to following Windows. Existing settings are retained unless explicitly changed.
Use `/USERDIR="D:\Rime data"` (or `/USERDIR=default`) and
`/DISPLAYLANGUAGE=system|en-US|zh-Hans|zh-Hant|ja-JP|ko-KR` for unattended overrides.
Japanese and Korean currently apply to Config UI; the native components keep their existing English and Chinese translations.
Changing the directory does not move or delete the existing data. The Settings
app does not register or unregister system components; use the installer or
uninstaller for the software lifecycle.

CI additionally builds the existing x86 targets on a Windows x64 runner and
runs their tests under WOW64. The native Windows ARM64 runner builds and tests
Server, CLI, Settings UI, native theme preview and TSF, and builds the ARM64X
forwarder. The ARM64 executables and matching SDK runtime DLLs are staged in
`output/ARM64/`. Both x64 and ARM64 jobs create four user packages each; x86 produces only its raw CI artifact.

Change the base version in `VERSION`, then run `xmake sync-version` to update
the Cargo workspace. Git history supplies the executable/installer build number.
Release maintainers can run ``pwsh update/bump-version.ps1 -tag <version> -updatelog``
to prepare VERSION, appcasts and the changelog without committing or tagging.
## Bundled scheme ownership and upgrades

Origin and Ice share the same installation identity. Xmake generates
`rabbit-bundle.manifest` from the actual staged resources (relative paths
and SHA256), including the Ice-only license. Installation stores the
previous inventory separately as `.rabbit-bundle-installed.manifest`, so
overlaying an archive cannot overwrite the ownership history.

The installer and portable helper retire only files absent from the new
manifest whose bytes match the previous inventory or the checked-in
historical release allowlist. The historical allowlist is derived from
Origin 1b6592b, Ice 6540735 and the pinned Rime Ice archive, including both
the original and Rabbit-patched T9 schema. Unknown files and modified
obsolete resources are retained. Cleanup never traverses user data,
junctions or symlinks; the Windows adapter verifies and marks for deletion
the same open file handle. A configured user directory overlapping managed
resources fails closed rather than deleting it.

Installer uninstall also removes the current package-owned resources.
New installer entries use `uninsneveruninstall` for scheme data so cleanup
is hash-aware; older Inno records still have their original uninstall
semantics. Portable uninstall instead unregisters the frontend and prunes
retired resources while retaining the current extracted bundle and userdata.

The full payload should be extracted/copied before running setup. The
helper refuses an incomplete current inventory before pruning. Do not
manually edit the generated manifests.
