# Build Weasel with Xmake

This branch uses Xmake for local builds and CI. From a clean checkout, no Git
submodules or manually staged Boost/librime SDK are required.

## Prerequisites

- Git and Xmake 3.1.3 or newer.
- MSVC Build Tools with Desktop C++, a Windows SDK, and ATL for each target
  architecture. Xmake locates the toolchain; no Developer Command Prompt is required.
- Stable Rust with Cargo. For the x86 build or installer, run:
  `rustup target add i686-pc-windows-msvc`.
- NSIS (only for packaging) and clang-format 18/rustfmt (only for formatting).

Xmake downloads Boost, the librime SDK and WinSparkle; Cargo downloads the published
`rime-api-xbuild` crate. You can optionally set `BOOST_ROOT` to an already built
Boost tree for the configured architecture.

## Local build

```powershell
xmake f -p windows -a x64 --toolchain=msvc -m release -y
xmake build
xmake build weasel-config-ui
```

Targets stage the executables in `output/` (x86 applications in `output/Win32/`).
Use `-m debug` when configuring for development. Generate a compilation database
with `xmake project -k compile_commands`; use `xmake clean` to clean build outputs.

```powershell
xmake lint
xmake lint --fix
xmake build TestRustDeployer
xmake run TestRustDeployer
```

## Installer

```powershell
xmake installer
# For a portable NSIS install:
xmake installer --makensis=C:/tools/nsis/makensis.exe
```

This builds Release for x86 and x64, builds Config UI, stages the pinned input
schemes and OpenCC data, and writes the installer and PDB archive under
`output/archives/`. It does not stop or modify the installed input method.
The installer ignores a single-architecture BOOST_ROOT override and uses Xrepo. NSIS only assembles the package. On ARM64 Windows, use an installer built with
`xmake installer --arm64`; that option also requires ARM64/ARM64EC C++ tools
and ARM64 ATL. Use `--arm32` as well if the legacy ARM TSF DLL is needed.

Change the base version in `VERSION`, then run `xmake sync-version` to update
the Cargo workspace. Git history supplies the executable/installer build number.
Release maintainers can run ``pwsh update/bump-version.ps1 -tag <version> -updatelog``
to prepare VERSION, appcasts and the changelog without committing or tagging.