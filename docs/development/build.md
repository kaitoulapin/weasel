# 构建与发布

本项目使用 Xmake 统一配置原生编译、依赖管理、Cargo 构建、测试以及发行包。普通开发无需手动准备 librime SDK 或还原 Git 子模块。

## 开发环境

- Git 和 Xmake 3.1.3 或更高版本。
- MSVC Build Tools、Desktop C++ 工作负载，以及目标架构对应的 Windows SDK。C++ 代码使用 C++23。
- Rust 稳定工具链、Cargo 和目标平台的 Rust 标准库。
- 执行静态检查时安装 rustfmt 和 Clippy。
- 打包需要 Inno Setup 7 和 7-Zip。构建任务会查找本机工具。找不到 Inno Setup 7 时，可以下载并校验固定的官方便携编译器；7-Zip 则需要预先安装或显式指定路径。

不要求 ATL、MFC 或 Visual Studio Developer Command Prompt。Xmake 会查找 MSVC 环境。

## 构建

在仓库根目录通过 PowerShell 执行：

```powershell
xmake f -p windows -a x64 --toolchain=msvc -m release -y
xmake build
```

Xmake 使用 Cargo 构建 Rust 可执行程序及供 native 组件使用的静态归档，使用 MSVC 编译原生 TSF、旧响应解析和 CXX 适配器，其中 IPC 客户端的管道传输及会话策略由 Rust 静态库提供。两种语言使用相同的 MSVC 静态运行时（MT），并提供 PDB 调试符号。

使用 `-m debug` 配置调试版本。Release 开启速度优化和适当的链接时优化（LTO）。TSF 源码本身不强制启用 LTO，但其最终链接可以包含经过 LTO 的依赖归档。

支持的目标架构如下。

| Xmake 架构 | Rust 目标三元组 | 程序输出目录 |
| --- | --- | --- |
| `x64` | `x86_64-pc-windows-msvc` | `output\` |
| `x86` | `i686-pc-windows-msvc` | `output\Win32\` |
| `arm64` | `aarch64-pc-windows-msvc` | `output\ARM64\` |

交叉编译前安装所需 Rust 目标及 MSVC 架构组件。

```powershell
rustup target add i686-pc-windows-msvc aarch64-pc-windows-msvc
```

TSF DLL 和调试符号统一复制到 `output\`。其中 `weasel.dll` 对应 x86，`weaselx64.dll` 对应 x64，ARM64 包还包含 `weaselARM64.dll` 和 `weaselARM64X.dll`。

生成 C++ 编译数据库或清理构建产物：

```powershell
xmake project -k compile_commands
xmake clean
```

构建行为由 Xmake 配置控制，不应以手动复制旧产物替代构建。

## librime 与其他依赖

稳定 Release（包括 `delivery=stable` 手动验收）使用与 `librime-sys-xbuild` 一致的已发布 SDK 源码提交，在 `xmake/packages/librime_revision.lua` 中固定发布标签与完整 SHA；Nightly 和日常开发从 [kaitoulapin/librime](https://github.com/kaitoulapin/librime) 的 `rabbit` 分支解析 HEAD。各架构使用同一份完整 SHA，SDK 包版本和缓存键按 SHA 与交付通道区分。Nightly 的 HEAD SDK 显式启用 `--messagepack_cache=y`，稳定 Release 保持原有 YAML 编译产物。引擎缓存与前端独立的 `build/rabbit.yaml` 不互相影响。

本地默认跟随 HEAD；需要复现稳定版内核时，可在运行 Xmake 前设置 `WEASEL_LIBRIME_DELIVERY=stable`。CI 解析后通过 `WEASEL_LIBRIME_REVISION` 与 `WEASEL_LIBRIME_DELIVERY` 传递同一不可变快照及缓存模式。显式指定历史 SHA 时默认不启用 MessagePack，可同时指定 `WEASEL_LIBRIME_DELIVERY=nightly` 选择启用。切换交付通道或提交后，应执行 `xmake f -c` 重新解析两者，避免复用上一次配置。升级稳定内核时应同时更新 Rust API 及其 sys 依赖的发布 pin。

SDK 由 librime 自身的 Xmake 构建系统生成，包含头文件、导入库、动态库及 OpenCC 数据。构建采用共享库、受管理依赖和合并插件方式。应用的 Cargo 构建通过 `LIBRIME_SYS_SDK_DIR` 使用这份 SDK，确保 C++ 和 Rust 消费者引用同一份原生库。

本项目使用已发布的 `rime-api-xbuild`，应用层禁止直接引入 librime 的 sys crate。该 API 所使用的 Rabbit librime 可能包含没有被官方上游收录的补丁。

在需要可复现的旧版本时，先设置完整提交 SHA，再重新配置。例如：

```powershell
$env:WEASEL_LIBRIME_REVISION = "<完整的 40 位 Git SHA>"
xmake f -c -p windows -a x64 -m release -y
xmake build
```

清除该环境变量并重新配置，可重新解析 Rabbit 分支 HEAD。

WIL、WinSparkle、GoogleTest 及其他原生依赖由 Xmake 管理。Boost.Serialization 只作为原有 IPC 序列化的测试参照。正常程序和安装包无需 Boost。

## 构建选项

| 选项 | 默认值 | 说明 |
| --- | --- | --- |
| `--tests` | `y` | 启用原生兼容测试目标 |
| `--tsf-diagnostics` | `n` | 编译 TSF ETW 与候选窗呈现坐标诊断 |
| `--independent-rendering` | `n` | 编译独立渲染呈现端及对应配置入口 |
| `--vello` | `n` | 编译可选 Vello 后端 |
| `--vello-gpu` | `n` | 在支持的实验目标中使用 Vello GPU（Sparse Strips） |

正常发布配置不包含实验渲染功能或 TSF ETW 诊断。独立渲染包需要同时开启 `--independent-rendering=y` 和 `--vello=y`，同一构建包含分离绘制与完全独立呈现两种运行时模式，无需额外编译选项。Sparse Strips 打包选项要求开启独立渲染。

例如，构建完整实验版的运行时：

```powershell
xmake f -p windows -a x64 -m release --tests=y --independent-rendering=y --vello=y --vello-gpu=y -y
xmake build
xmake build weasel-renderer
```

Renderer 是非默认构建目标，其二进制文件复制至 `build\renderer-stage\x64\`（其他架构用相应子目录）。打包任务会从这里收集 Renderer 及 PDB。手动构建时不应假定它已经出现在安装目录。

## 安装包和便携包

### 打包命令

```powershell
xmake installer --arch=x64 --flavor=origin
xmake portable --arch=x64 --flavor=ice
xmake installer --arch=x64 --flavor=all
xmake portable --arch=arm64 --flavor=all
```

打包默认使用 x64 Ice。`--arch` 可指定 `x64` 或 `arm64`，`--flavor` 可指定 `origin`、`ice` 或 `all`。本地实验若只需要一份包，指定 `origin` 即可。

允许指定已有打包工具的路径：

```powershell
xmake installer --arch=x64 --flavor=origin --iscc=C:/tools/InnoSetup7
xmake portable --arch=x64 --flavor=origin --sevenzip="C:/Program Files/7-Zip/7z.exe"
```

打包任务自行建立 Release 配置，关闭测试依赖。它先编译目标架构所需的 TSF 组件，再编译同架构应用程序，最后从显式输入资源组装发行包，而不是直接压缩整个 `output\` 目录。

实验版打包和普通开发配置的差异见[实验渲染功能](../user/experimental.md)。完成打包后，如需继续执行原生测试，请重新配置 `--tests=y`。

### 产物名称

所有压缩包存放在 `output\archives\`。

```text
weasel-<arch>-<version.commit>-<origin|ice>-installer.exe
weasel-<arch>-<version.commit>-<origin|ice>-portable.7z
weasel-<arch>-<version.commit>-symbols.7z
```

`<version.commit>` 包含三段基础版本、Git 构建号和短提交 SHA。独立渲染包额外插入 `-independent`，其中 Vello GPU 实验包使用 `-independent-vello-gpu`。诊断构建通过 `--tsf-diagnostics=y` 启用，产物名称额外插入 `-tsf-diagnostics`，避免与同一提交的普通构建相互覆盖。同一架构、同一构建的两种方案包共用调试符号压缩包。

安装版和便携版的实际注册行为、数据目录及升级方法见[安装与更新](../user/install.md)和[便携版](../user/README-PORTABLE.md)。打包本身不会注册或改动已经安装的输入法。

### 代码签名

安装包和便携包支持 Windows Authenticode 代码签名。签名使用 Windows SDK 的 SignTool，采用 SHA-256 文件摘要和 RFC 3161 时间戳，不引入第三方签名工具。Inno Setup 还会在编译时签名安装器、卸载器及其必要的临时副本。

默认不签名。若本地已在 `CurrentUser\My` 证书库中创建或导入带私钥的代码签名证书，可通过 PowerShell 选择证书，然后正常打包：

```powershell
Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert |
    Select-Object Subject, Thumbprint, HasPrivateKey

$env:WEASEL_SIGNING_CERT_THUMBPRINT = '<证书指纹>'
xmake installer --arch=x64 --flavor=origin
xmake portable --arch=x64 --flavor=origin
```

可以将 `WEASEL_SIGNING_CERT_THUMBPRINT` 保存为用户级环境变量，使之后新开的终端自动启用签名。指纹不是秘密，不需要将证书私钥导出为 PFX，也不需要在本地设置密码。若 SDK 的 SignTool 不在默认搜索路径中，可设置 `WEASEL_SIGNTOOL` 为其完整路径。

普通增量编译不会重复签名。已有编译产物可显式签名：

```powershell
xmake build
xmake sign --arch=x64
```

打包任务在临时目录签名本项目的 EXE、TSF DLL 及 Rabbit 分支的 `rime.dll`，签名后再生成资源清单和压缩包。两种预装方案复用相同的已签名公共文件，避免时间戳导致公共文件摘要不一致。WinSparkle 和 plum-rs 等固定来源的第三方二进制保持原始字节。便携归档本身不是 PE 文件，不使用 Authenticode；其项目二进制文件带有签名。

GitHub 仓库的 Secrets 使用以下名称：

| Secret | 内容 |
| --- | --- |
| `SIGNING_CERT_BASE64` | 包含私钥的自签名代码签名证书 PFX，经 Base64 编码 |
| `SIGNING_CERT_PASSWORD` | PFX 的导出密码 |

本仓库的 push 和手动触发构建在 GitHub 托管 Windows Runner 中临时导入证书。外部 PR 和其他仓库的构建保持无签名，不能取得签名 Secrets。签名的可信构建必须通过时间戳和签名验证，否则不会上传产物或自动发布 Release。Runner 仅为验签临时信任公开证书，并在完成后清理证书及私钥；本地打包不会改变 Windows 信任库。

自签名证书并非公共 CA 发行的证书。若本机尚未信任它，签名可以成功，但 Windows 可能报告证书链不受信任；如已在本机建立信任，可设置 `WEASEL_SIGNING_REQUIRE_TRUST=1` 强制进行严格验签。自签名也不保证消除 SmartScreen 警告。请保护 PFX 私钥，仅公开分发证书的公钥部分。

### 预装资源管理

Origin 依靠固定提交的 7 个 Rime 资源仓库组装。Ice 使用经过 SHA-256 验证的雾凇拼音 `2026.06.30` 发行归档，保留其 Weasel 配置和输入方案，排除 Squirrel 配置、移动 T9 方案及私有 Lua 过滤器。两种方案包均将默认候选数设为 6。

Ice 另附智能直角引号处理器，按输入方案处理器顺序在 punctuator 前插入 Lua 处理器。此处理器不混入 Origin 包。

方案安装程序 plum-rs 的版本及各架构资源摘要在 `xmake/packages/plum_release.lua` 中固定（当前为 `v0.1.8`）。解包与重用缓存时均应验证资源身份及摘要。

安装版与便携版保留原有二进制路径；文档集中在 `docs/`，其中 `README.txt` 是本项目说明，`README-UPSTREAM.txt` 是上游 README 的原样快照（上游提交 `3c7b5a5`），许可证只有一份。覆盖安装时仅清理校验匹配的旧根目录文档。

所有包以 `metadata/rabbit-bundle.manifest` 记录预装资源的相对路径和 SHA-256 摘要。成功安装后将资源归属另存为 `metadata/.rabbit-bundle-installed.manifest`，覆盖新包不会覆盖上一包的归属记录。

清理只移除满足条件的旧资源：其已不再属于新包，且实际字节匹配上一包清单或受校验的历史版本允许清单，包括历史 T9 文件。未知或用户修改过的文件保留。

系统注册适配器对可以删除的资源执行路径和文件句柄验证，不遍历用户数据目录、目录联接或符号链接。当用户数据与受管理目录重叠时拒绝清理。缺少新包清单中的文件时，同样拒绝执行不完整的安装。

普通卸载执行包资源清理和系统注销。便携卸载只注销系统组件及清理历史遗留资源，保留当前解压包和用户文件。

相关实现分布于 `xmake/install/`、`resource/rime/legacy-bundle.manifest` 和配置 CLI 的 `bundle.rs`、`portable.rs`。

## 构建脚本结构

| 路径 | 职责 |
| --- | --- |
| `xmake.lua` | 项目配置和各组件目标 |
| `xmake/packages/` | 原生 SDK 与依赖 |
| `xmake/rust/` | Cargo 目标、CXX 生成、原生链接及 Clippy |
| `xmake/windows/` | MSVC 架构映射、DPI 清单和 ARM64X 转发 |
| `xmake/install/` | 预装资源、安装包、便携包和产物清单 |
| `installer/` | Inno Setup 的安装及卸载逻辑 |
| `xmake/version/` | 版本同步与构建标识 |
| `update/` | Appcast 生成、更新签名公钥及测试 |
| `xmake/lint/` | 代码格式和 C++ 静态分析 |

生产 Server 通过 `xmake/rust/server.lua` 调用 Cargo 的 `WeaselServer` 二进制目标，编译 Windows 资源和清单。它不再经由原有 C++ 宿主完成最终链接。

## 版本与持续集成

基础版本位于 `VERSION`，格式为 `major.minor.patch`。修改后执行：

```powershell
xmake sync-version
```

同步所有内部 Cargo 包版本和锁文件。普通构建校验版本一致性，不自动改写项目清单。Git 历史提供 Windows 文件版本中的构建号与提交标识。

持续集成统一由 `.github/workflows/ci.yml` 编排。可复用工作流（`workflow_call`）在同一提交中按职责拆分：

- `quality-*.yml`：格式、构建计划、Clippy 和 Clang-Tidy。
- `test-*.yml`：原生回归、ETW 诊断和 IPC 性能。
- `build-*.yml`：各架构、普通及实验发行产物。
- `release-*.yml`：产物与 Appcast 校验、上游及 Rabbit 发布。

GitHub Actions 不支持 `.github/workflows/` 子目录，因此使用职责前缀。实际发布与 Appcast 校验脚本集中在 `.github/scripts/release/`，由各工作流直接调用。

每个可复用工作流保留单独的执行任务，总编排仍直接核验原有 job ID 的结果，避免按组聚合掩盖失败或跳过。入口保留触发器、依赖关系和发布授权，只有打包与 Appcast 校验任务显式接收必要的签名密钥。

各任务按职责并行运行，而不将所有检查集中到一个 x64 打包任务。

| 任务 | 职责 |
| --- | --- |
| lint（Linux） | 格式检查、解析完整 librime SHA 与构建版本、验证 CI 门禁及 Appcast 生成 |
| Rust workspace Clippy (x64) | Rust 工作区静态检查 |
| TSF Clang-Tidy (x64) | 全量 TSF C++ 静态分析，告警即错误，必需发布门禁 |
| Windows x64 code tests | 原生与 Rust 回归、配置及主题测试 |
| Windows TSF diagnostics | 显式启用 ETW 的 TSF 测试 |
| Windows x64 packages | 普通安装/便携包、签名、实际 WinSparkle 和安装升级验证 |
| Windows x64 experimental packages | 仅在计划包含实验包时构建及验证实验发行 |
| Windows x86 (cross build) | 交叉构建、WOW64 测试及原始测试产物 |
| Windows ARM64 (native) | 原生构建测试、交付包与 PE 架构及 ARM64X 校验 |
| Windows IPC contention (advisory) | 独立 IPC 冷、热连接性能报告，不作为发布门禁 |

Required CI checks 汇总所有必需任务；只有计划中明确不需要的实验包任务可以跳过。Validate Rabbit delivery and Appcasts 验证真实产物、对应的签名与信息源，之后才允许发布。最终的 Verify delivery and publication outcome 检查发布任务未被意外跳过，并核对发布结果。正式标签只构建普通发行包，不因计划内实验任务跳过而阻断发布。

手动运行 CI 时可选择 `delivery=nightly` 或 `delivery=stable`，验证相应的完整发行计划和签名 Appcast，但不发布版本。

### 构建缓存

Windows 构建共享 `.github/actions/setup-build-cache/action.yml`，使用三层缓存：

- Xmake SDK：缓存 Xmake 实际的全局包安装目录，按宿主架构、Xmake 版本、工作负载、完整 librime 提交 SHA、MSVC/Windows SDK 指纹和 SDK 依赖定义摘要区分。采用 GitHub 官方缓存 Action，仅在整个任务成功时保存，不从旧键回退。安装器与 IPC 性能测试独立使用缓存键；ARM64 多架构任务必须完成全部构建与测试，失败任务不会占用不可覆盖的缓存键。修改业务源码、静态分析配置或内置方案配方不会使 SDK 缓存失效；若任务新增架构或包配置，应更新对应的工作负载键。
- Cargo 下载：按 Cargo.lock 摘要缓存 registry 索引、归档及 Git 数据库；允许复用部分旧下载，不缓存凭据和已解压的构建结果。
- sccache：通过 GitHub Actions 缓存受支持的 Rust 编译请求结果，使用绝对路径作为 Cargo 编译器包装器；PR 只读，缓存不可用时可回退到正常编译。

Linux 格式检查任务独立缓存 Xmake 本身及 Xmake 管理的 LLVM。Windows Tidy 任务也独立缓存 LLVM，按宿主平台和固定 LLVM 版本定义区分；不随 librime SHA 变化重复下载。其 SDK 缓存仅包含 Weasel SDK 包目录。

不会整体上传 `.objs`、Cargo `target` 目录、签名二进制或安装包作为构建缓存。发行产物仍独立组装与验证。缓存命中不替代任何测试或签名校验。

### 发行流程

发行任务只接受与 `VERSION` 基础版本匹配的 `<版本>-rabbit.<正整数>` 标签，并验证该提交属于 `rabbit-ime` 历史。通过构建和验证后发布 x64、ARM64 各 4 个用户发行包及各 1 份调试符号，共 10 个发行资产，另有 8 份包类型专用 Appcast XML。

主线 `rabbit-ime` 的 push 在所有架构构建及验证成功后，自动更新固定 `latest` 标签的 Nightly 预发布。Nightly 保留上述 10 个非实验发行资产和 12 份 Appcast XML，另提供 5 个 x64 实验资产（Origin、Ice 各自的安装包及便携包，以及共用的调试符号）。实验包名包含 `-independent-vello-gpu`，构建时启用 `--independent-rendering=y --vello=y --vello-gpu=y`，ETW 诊断默认关闭，运行时仍可选择传统模式。正式发行不包含实验资产，其他构建产物仅保留在 GitHub Actions。Nightly 不取代最新正式发行，也不会由其他分支、PR 或正式发行标签触发。Nightly 的更新日志由 CI 自动生成：以当前构建可达的上一正式 Rabbit 标签为基准（首次发行前回退到上游版本标签），按提交类型分组列出变更并附上提交与完整差异链接。滚动标签更新不会丢失自上一正式版本以来的变更记录；超过 200 项时只展示最近 200 项，其余可从完整差异链接查看。正式发行的说明生成方式保持不变。

### 自动更新

`metadata/rabbit-update.txt` 在打包阶段标记架构、Origin/Ice、普通/实验及安装/便携类型。WinSparkle 在运行时选择对应的 Appcast，版本比较使用 Windows 四段数字文件版本。无有效包标识的开发或诊断构建仅提供手动 GitHub 页面跳转。

CI 使用 `update/generate-appcast.py` 根据实际发行文件生成 XML，正式版通过 `releases/latest/download/`，Nightly 通过 `releases/download/latest/` 提供固定入口，无需 GitHub Pages。正式版 8 份、Nightly 12 份，分别匹配安装包及便携包。便携信息源只提供浏览器下载链接。

安装包既按现有 Authenticode 流程签名，又通过 WinSparkle Ed25519 对最终文件字节签名。CI Secret `RABBIT_UPDATE_ED25519_KEY` 保存私钥，仓库只存放 `update/eddsa-public-key.txt` 中的公钥；CI 校验两者匹配并验证每个签名后才发布；x64 CI 使用真实 WinSparkle DLL 在隔离桌面验证签名接受、篡改拒绝、版本排序、最低系统版本、架构匹配、便携通知和手动检查的窗口可见性。密钥需妥善备份，不能无迁移地轮换公钥。

WeaselServer 的应用清单声明 Windows 10/11 兼容性，以免操作系统版本判断错误而过滤有效更新。安装器使用原用户身份启动服务，启动显示参数为 `SW_SHOWNORMAL`；服务自身仍是无主界面的后台程序，但 WinSparkle 后续可以正常显示更新窗口。

本地测试和代码检查入口见[测试与诊断](testing.md)。
