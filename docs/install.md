# Build Weasel with Xmake

This branch uses Xmake for local builds and CI. From a clean checkout, no Git
submodules or manually staged Boost/librime SDK are required.

## Prerequisites

- Git and Xmake 3.1.3 or newer.
- MSVC Build Tools with Desktop C++, a Windows SDK, and ATL for each target
  architecture. Xmake locates the toolchain; no Developer Command Prompt is required.
- Stable Rust with Cargo. For cross-architecture developer builds, add the
  matching Rust target (`i686-pc-windows-msvc` or `aarch64-pc-windows-msvc`) and
  MSVC/ATL components.
- NSIS (only for packaging) and clang-format 18/rustfmt (only for formatting).

Xmake downloads Boost, the librime SDK and WinSparkle; Cargo downloads the published
`rime-api-xbuild` crate. You can optionally set `BOOST_ROOT` to an already built
Boost tree for the configured architecture.

## Local build

```powershell
xmake f -p windows -a x64 --toolchain=msvc -m release -y
xmake build
```

Targets stage the executables in `output/` (x86 applications in `output/Win32/`).
Use `-m debug` when configuring for development. Generate a compilation database
with `xmake project -k compile_commands`; use `xmake clean` to clean build outputs.

Both modes use the static MSVC runtime and emit native PDBs. Debug disables
compiler and linker-time optimizations; Release uses speed optimization, LTO
for native components, and dead-code folding at final links. TSF sources are
compiled without LTO while their final link inherits it from IPC/UI archives.

```powershell
xmake lint
xmake lint --fix
xmake build weasel-config-test
xmake build weasel-config-ui-test
```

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

## Installer

```powershell
xmake installer
# For a portable NSIS install (directory or executable):
xmake installer --makensis=C:/tools/nsis
```

This builds Release for x64 (including Config UI) and the x86 TSF/Setup targets, stages the pinned input
schemes and OpenCC data, and writes the installer and PDB archive under
`output/archives/`. It does not stop or modify the installed input method.
The installer ignores a single-architecture BOOST_ROOT override and uses Xrepo.
NSIS only assembles the package. This branch currently packages native x64
Windows 11 or later; other platforms are deferred.

CI additionally builds the existing x86 targets on a Windows x64 runner and
runs their tests under WOW64. The native Windows ARM64 runner builds and tests
Server, CLI, Settings UI, native theme preview and TSF, and builds the ARM64X
forwarder. The ARM64 executables and matching SDK runtime DLLs are staged in
`output/ARM64/`. These jobs produce build artifacts, not alternative installers.

Change the base version in `VERSION`, then run `xmake sync-version` to update
the Cargo workspace. Git history supplies the executable/installer build number.
Release maintainers can run ``pwsh update/bump-version.ps1 -tag <version> -updatelog``
to prepare VERSION, appcasts and the changelog without committing or tagging.