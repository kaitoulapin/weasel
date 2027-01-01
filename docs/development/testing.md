# 测试与诊断

本项目的测试目标包括兼容旧输入协议、保持候选窗几何与视觉结果、验证资源所有权，以及确认安装程序和设置功能的实际行为。

迁移或修复前应尽量保存可重复的旧版本参照，分别比较协议、功能和画面，不以“能够编译”替代运行结果。

## 常规检查

在仓库根目录运行：

```powershell
xmake lint
xmake clippy
```

`lint` 使用 Xmake 管理的 LLVM（当前为 23.1.4）和 rustfmt 检查 C++ 与 Rust 格式，并拒绝 Rust 应用 crate 直接引入 librime sys 依赖。修正格式时使用：

```powershell
xmake format
```

`clippy` 检查当前架构支持的 Rust 工作区、全部特性和测试目标，将警告视为错误。它使用 Xmake 解析的 librime 和 WinSparkle SDK，不要求手动为不同目标准备 DLL。

### C++ 静态分析

根目录的 `.clang-tidy` 遵循 [C++ Core Guidelines](https://isocpp.github.io/CppCoreGuidelines/CppCoreGuidelines)。本项目倾向使用 snake_case，并保留 Windows COM 重写、外部 ABI 和生成代码的原始标识符。

```powershell
xmake tidy
xmake tidy --strict
xmake tidy weasel-tsf-ui
xmake tidy -f weasel-tsf/common/geometry.ccm weasel-tsf-common
```

静态分析使用独立的 clang-cl 配置与模块文件，存放在 `build\clang-tidy\` 下，不直接复用 MSVC 的 IFC 文件。默认覆盖完整 TSF C++ 生产源码，包括 common、state、IPC、UI、COM 主模块与 opt-in ETW 诊断路径；仅编译分析用原生静态库，不生成部署用 DLL，也不会覆盖 `output/`。可指定单个目标或 `-f` 缩小分析范围，测试夹具需要显式选择。生成的 CXX 代码和第三方头不计入项目分析范围。默认本地分析仍报告告警；CI 的独立 Windows x64 `tidy-x64` 任务使用 `xmake tidy --strict`，将项目告警提升为错误，并要求完整、非空的分析范围。告警、分析失败或意外跳过均阻止必需检查与发布。LLVM 工具链独立缓存，不随 librime 版本变化失效。

## 自动化回归

使用开启测试的发行配置：

```powershell
xmake f -p windows -a x64 --toolchain=msvc -m release --tests=y -y
xmake build
xmake test -v --output-on-failure -g native
xmake build weasel-config-test
xmake build weasel-config-ui-test
```

`weasel-config-ui-test` 仅适用于支持设置界面的 x64、ARM64 架构。单独运行 Rust Server、Engine 或 IPC 的测试：

```powershell
xmake build weasel-server-test
xmake build weasel-engine-test
xmake build weasel-ipc-test
```

原生测试使用 GoogleTest。可以只构建并运行特定目标。

`test/` 下的 C++ 测试按功能归入 `test-*` 目录，目录使用 kebab-case，源码使用 snake_case 与 `.cc`（模块接口 `.ccm`、头文件 `.h`）。共用入口和 Boost 档案对照头放在 `test/support/`；交互式 IPC 工具位于 `test/test-ipc-manual/`。旧版 A/B 实现仍保留原行为。原生测试 Xmake target 与测试目录同名，自动化测试统一注册为 `<target>/native`；GoogleTest 用例名不变。交互式工具及性能基准不注册为普通自动化测试。

```powershell
xmake test test-engine/native
xmake run test-render
xmake run test-rust-style
xmake run test-system-theme
```

可通过 `--gtest_filter` 筛选 GoogleTest 用例，例如：

```powershell
xmake run test-common --gtest_filter=Text.*
```

原生响应解析、窗口消息循环和管道生命周期测试需要 Debug 配置：

```powershell
xmake f -p windows -a x64 --toolchain=msvc -m debug --tests=y -y
xmake test -v --output-on-failure test-response-parser/native
```

关停服务、窗口重建和管道重连测试使用独立夹具。交互式 `test-ipc-manual` 工具不是自动化测试，应根据其参数和测试环境手动使用。

自动测试内容主要包括以下边界。

| 测试领域 | 验证重点 |
| --- | --- |
| 会话与输入 | 输入策略、会话标识、焦点、上屏、候选选择、样式和维护恢复 |
| IPC 与档案 | 旧指令编号、UTF-16 数据、回复边界、Boost 档案对照、确定性超时、迟到确认、取消、会话恢复及 Worker 生命周期 |
| 排版 | 字形自然宽度、行高、基线、候选尺寸、DPI、换行和反向布局 |
| 交互和窗口 | 版本对应、翻页、高亮、鼠标命中、重入和销毁 |
| 配色配置 | 动态系统颜色、命令行与界面校验、配置覆盖、主题和预览 |
| 安装与更新 | 架构、用户目录与语言设置、切换预装资源、升级卸载清理、Appcast 签名及实际 WinSparkle 窗口可见性 |

涉及等待与并发的正确性测试应使用事件、明确握手及可观察的对端状态同步，而不是假设共享 Runner 一定能在固定时间内调度新线程。性能阈值不应代替这些确定性回归。

## Server A/B 实例对照

Server Rust 移植提供了真实旧、新二进制重放工具：`test/test-server-runtime/compare.py`。旧 C++ 兼容性夹具仍保留在测试目录中，用作独立参照。

准备同一 Windows 架构的两份可执行文件，各自保留与之匹配的 `rime.dll` 和 `WinSparkle.dll`。从仓库根目录运行：

```powershell
python test/test-server-runtime/compare.py <旧版Server.exe> <新版Server.exe>
```

该测试使用隔离管道、窗口类、临时注册配置和合成词库，对比实际输入 IPC 回复。默认重放 40 项请求，包括双会话、按键、候选选择、高亮和翻页、焦点、维护重连及退出。只归一化与具体进程相关的会话应答标识。

如果有交互式 Windows 桌面，可以再比较服务通知窗：

```powershell
python test/test-server-runtime/compare.py <旧版Server.exe> <新版Server.exe> --notices
```

测试在固定背景上检查中英文提示窗的位置、实际 RGB 像素及自动隐藏，产物保留于 `build/server-runtime-ab/`。它不修改真实安装的输入法。

隔离的独立渲染试验不能借用真实安装目录的 Renderer 身份。严格模式的完整视觉验证需要使用真实注册环境或专门的受信测试端点，不能为了让测试通过而关闭生产身份验证。

## 候选窗迁移差分

`test-render` 的图形差分夹具保留迁移前的 C++ 测量和绘制适配器。常规测试比较真实 Direct2D 离屏图像的像素哈希、完整布局及生命周期；生产 DLL 不链接旧测量契约。CI 的独立呈现配置额外运行同一组候选窗测试。

在 Release 配置中运行以下基准，两条路径都使用实际隐藏 HWND、同样的字体、DPI 和候选数据。CI 记录每帧耗时但不设置共享 Runner 的延迟阈值。

```powershell
xmake run test-render --gtest_filter=FrameSnapshotBenchmark.DISABLED_FullFrameConstruction --gtest_also_run_disabled_tests --gtest_repeat=3
```

## 输入 IPC 争用测试

独立的 Windows IPC contention 任务运行当前 Rust `MessageClient` 与 Rust 服务端的隔离测试，不注入宿主应用，不连接已安装的输入法。每组默认记录 12 次独立冷连接、1 次预热及 500 次热按键；重连单独统计。八组包括空闲、12 路争用和 32 路极端争用，以及不同 Actor/回复线程优先级的对照。

- 冷连接测量管道连接及 Echo 确认，期限为 3,000 ms，不代表完整进程启动或词典加载。
- 热按键只测已经确认连接后的实际请求，期限为 500 ms；不把预热或重连时间混入热按键分布。
- 报告记录 P50/P95/P99、最大值、超时、错误、迟到确认和完整样本数，并保留 CI 产物。共享 Runner 的性能波动不设硬性延迟门禁；正常回归仍是必需检查。

本地可使用 `xmake build weasel-server-priority-bench`；真实原生客户端目标是 `benchmark-ipc-priority-client`。合成测试资料、环境变量、运行命令和预启动 Worker 的历史 A/B 数据见仓库中的 `test/test-server-runtime/README.md`。

传统客户端迁移的独立 A/B 另在 `test-response-parser`：`ClientMigration.BothClientsPreserveSessionProtocolAndReplyBody` 常规执行，验证命令、参数、会话与 UTF-16 回复的一致性；以下 Release 测试记录冷连接和暖按键，分别覆盖空闲、12 路与 32 路争用，不对共享 Runner 的延迟作硬性断言。

```powershell
xmake f -m release --tests=y
xmake build test-response-parser
xmake run test-response-parser --gtest_filter="ClientMigration.DISABLED_*AB" --gtest_also_run_disabled_tests
```

## 自动更新验证

`test/TestWinSparkleUpdate.py` 使用真实 WinSparkle DLL、Server 应用清单、隔离 GUI 测试进程及本地测试信息源，不修改真实安装的输入法。匹配架构的构建输出准备好后可运行：

```powershell
python -B test/TestWinSparkleUpdate.py --dll output/WinSparkle.dll --server output/WeaselServer.exe --openssl "$env:ProgramFiles\Git\usr\bin\openssl.exe"
```

测试读取实际安装器启动显示参数，分别确认发现更新和已是最新版时出现可见窗口，而不只判断 SDK 回调成功。还验证系统版本过滤、版本排序、架构、签名成功及篡改/缺失签名拒绝、便携通知。CI 的普通 x64 打包任务执行该检查。Appcast 生成和最终发布资产验收是独立的交付检查。

## 预览像素对照

`weasel-config-ui/src/preview.rs` 提供忽略测试 `preview_backbuffer_parity`，用于捕获实际 Direct2D 的预乘 BGRA 后缓冲区。

使用匹配的 librime SDK、Cargo 目标、运行时 DLL、DPI 和字体，确保参照文件目录存在。直接运行 Cargo 时须提供匹配的 SDK，并使动态库可加载。例如在 Rust 工作区运行：

```powershell
$env:LIBRIME_SYS_SDK_DIR = "<匹配架构的 librime SDK 绝对路径>"
$env:PATH = "$env:LIBRIME_SYS_SDK_DIR\bin;$env:PATH"
$env:WEASEL_PREVIEW_PARITY = "<参照帧目录>"
cargo test -p weasel-config-ui --features preview-pixel-test --release preview_backbuffer_parity -- --ignored --nocapture
```

只有显式设置 `WEASEL_PREVIEW_RECORD=1` 才记录参照帧。普通回归测试不得自动更新基准来掩盖差异。

测试覆盖普通横向、竖直、文字竖排、内联预编辑、无阴影及旧布局兼容方式。该测试检查配置颜色、帧范围及预乘 BGRA 字节，不依赖屏幕背景。

系统颜色的截图夹具依赖交互式桌面。创建输出目录后可以运行：

```powershell
xmake run test-system-theme <截图目录>
```

## 独立 Renderer 测试

在与测试目标相同的架构和编译特性下构建独立 Renderer。使用其实际暂存路径，不使用已经安装并运行的 Renderer。

```powershell
xmake f -p windows -a x64 -m release --independent-rendering=y --vello=y --vello-gpu=y -y
xmake build weasel-renderer
```

在 Rust 工作区设置暂存的可执行文件路径：

```powershell
$env:WEASEL_RENDERER_TEST_EXE = (Resolve-Path "..\build\renderer-stage\x64\weasel-renderer.exe").Path
cargo test --release -p weasel-platform --features independent-renderer,independent-presenter,vello-gpu,renderer-supervisor actual_tip_strict_backends -- --ignored --nocapture --test-threads=1
```

根据验证目的修改过滤测试名。

实验包 CI 通过 `xmake build weasel-renderer-test` 执行确定性的跨进程 HWND 树和焦点身份回归。该测试不抢占用户的键盘焦点，不依赖实际 GPU 渲染。同一入口检查实际窗口 Z 序：仅重叠、可见且属于有效前台窗口组的顶置弹窗允许触发恢复，无关窗口、无重叠或隐藏候选窗均不触发。

| 测试 | 目的 |
| --- | --- |
| `actual_tip_copy_presenter` | 真实独立进程及共享像素呈现 |
| `actual_tip_copy_presenter_resizes_slots` | 共享槽容量变化 |
| `actual_tip_strict_backends` | 禁止传统回退时的后端呈现 |
| `renderer_restarts_without_input_and_stops_with_owner` | 关闭状态不启动、热启用、崩溃恢复与服务退出 |
| `actual_renderer_hot_enable_first_frame` | 分离呈现四后端冷启用、同宿主重连及禁止意外回退 |
| `owned_hot_enable_first_frame` | 完全独立呈现四后端的真实 HWND 首帧与退出 |
| `actual_tip_persistent_surface` | 持久 GPU 合成路径 |
| `actual_tip_persistent_surface_fallback` | 持久合成不支持时的兼容协商 |
| `actual_tip_pulls_bgra_handles` | 共享 BGRA 资源的 Pull 句柄方式 |
| `actual_tip_pulls_persistent_handles` | 持久合成资源的 Pull 句柄方式 |
| `composition_swapchain_cross_process_retirement_and_reuse` | Windows 11 上合成缓冲区退休与跨进程资源复用 |
| `renderer_window_ab` | 传统、分离、完全独立路径的真实 HWND、像素、交互及响应对照 |
| `renderer_window_ab`（`WEASEL_WINDOW_BENCH_POPUP=1`，owned） | 真实跨进程顶置列表、嵌套提示窗与候选窗竞争；验证自动恢复、无关窗口保留及焦点不变 |
| `multi_host_window_ab` | 八个宿主切换、资源总量和 Renderer 重连 |
| `vulkan_native_popup_capabilities`、`vulkan_inherit_alpha_probe` | 原生 Vulkan 窗口能力与 DWM 透明合成 |
| `actual_presentations_report_the_selected_api_and_fallback` | 隐藏窗口的实机绘制设备、DX12/Vulkan 及回退诊断 |

这些忽略测试需要真实设备和交互式桌面。部分测试需要特定系统能力或额外夹具，不应将其跳过视为已经通过。

## 性能测量

输入法涉及同步按键处理、排版、进程通信、GPU 提交和屏幕合成，不能用单个绘制耗时代表整个输入体验。

测试记录至少应包含：

- Windows 版本、CPU、GPU、图形驱动、架构、Rust/原生工具链及 DPI。
- 相同的候选文本、字体、布局和样式。
- 冷启动、稳定帧、空闲重连或负载争用等测量场景。
- 耗时中是否包含测量、编码、IPC、GPU 回读以及真实呈现。
- 内存计数口径，例如进程私有提交、工作集和 GPU 共享内存。

使用 `candidate_backend_benchmark` 可以对比相同的实际候选帧。

```powershell
$env:WEASEL_BENCH_RENDERER = "dx12"
$env:WEASEL_VELLO_ALGORITHM = "sparse"
$env:WEASEL_BENCH_NO_READBACK = "1"
cargo test --release -p weasel-platform --features independent-renderer,vello-gpu candidate_backend_benchmark -- --ignored --nocapture --test-threads=1
```

每种设备或算法使用新的独立进程运行。清除上一场景的环境变量再切换测试配置。`WEASEL_BENCH_RENDERER` 支持 `d2d`、`d2d-cpu`、`dx12`、`vulkan`；`WEASEL_VELLO_ALGORITHM` 支持 `classic` 和 `sparse`，需要编译对应实验特性。

以下环境变量用于开发测试，不是用户配置或 GUI 选项。

| 变量 | 用途 |
| --- | --- |
| `WEASEL_BENCH_PREWARM=1` | 测量图形设备预热后的首次候选帧 |
| `WEASEL_BENCH_NO_READBACK=1` | Vello 等待 GPU 完成，不复制像素回 CPU |
| `WEASEL_BENCH_ALLOCATOR=1` | 输出图形资源分配统计 |
| `WEASEL_BENCH_CYCLES` | 重复布局及 DPI 的测试周期 |
| `WEASEL_BENCH_OUTPUT` | 输出回读帧的目录 |
| `WEASEL_VELLO_TUNING=baseline` | 在实验构建中关闭部分资源复用和默认 Sparse 调优 |
| `WEASEL_VELLO_MEMORY_BLOCKS` | 实验分配块范围，例如 `4:16`，单位为 MiB |
| `WEASEL_VELLO_INIT_THREADS` | 指定 Classic 初始化线程数 |
| `WEASEL_VELLO_DX12_BINDINGS` | Sparse DX12 的非采样器描述符容量 |
| `WEASEL_VELLO_FONT_COPY=1` | 使用字体数据复制路径，对照共享字体数据 |

只有在具有完整测量边界时，才能比较不同模式的延迟、内存和视觉变化。历史迁移的数字不应当作当前构建在所有机器上的性能保证。

## 运行时诊断

可在设置的“维护”页面打开日志目录，或执行：

```powershell
weasel-config folder path log
weasel-config experimental status
```

后者要求编译实验功能。它读取最近的实际呈现类型、绘制设备、Renderer 优先级及后端详情，而不是仅打印配置偏好。WARP 仍能经 DirectComposition 呈现，Vello 也可能因图形接口或设备能力回退到 BGRA 回读；判断实际设备应读取 `drawing_device` 字段。输入事件或候选帧的细节不应无目的记录在长期日志中。

Rabbit 应用层诊断统一使用 `tracing`，位于日志目录的 `rabbit-logs/` 子目录。`server-<session>.log`、`renderer-<session>.log` 和 `client-<session>.log` 按 Windows 会话与进程角色区分，每份最多 1 MiB，保留 3 份历史文件。服务启动时清理超过 7 天且没有当前写入者的旧会话文件；旧版本文件保留只读，不继续增长。算法服务及 Renderer 使用有界异步队列，写盘线程为 Below Normal，写入失败和轮转失败不扩大文件预算；队列满时丢弃诊断事件，并在正常写入者退出或客户端批次写入时记录丢弃数；强制结束进程可能丢失尚未写盘的记录。TSF 宿主不初始化全局订阅器、不新建常驻日志线程，渲染客户端事件由现有连接回调限量写入。

设置界面按需读取 `server-<session>.state` 和 `renderer-<session>.state`，它们是原子覆盖的有界当前状态快照，不是历史日志；仅在状态改变时发布，后台进程存活标记防止过期信息冒充当前状态。普通构建记录实际渲染故障，逐帧呈现、清屏和几何跟踪仅在 TSF 诊断构建中记录。后台进程存在不意味着已经产生并成功呈现第一帧。

`cargo test -p weasel-platform --features logging --lib` 覆盖轮转、容量、锁定归档、异步队列饱和、过期清理及状态快照测试。Windows 代码测试通过 Xmake 的 `weasel-config-ui-test` 独立执行该检查；librime 日志和 ETW Provider 不受迁移影响。

分析偶发闪烁时，应区分候选窗 HWND 被隐藏、合成面暂时为空、帧未出队和 TSF 组合输入真正结束。可视化采样和同步事件记录有助于建立时间关联，不应只凭使用了某个后端就推断根因。

### TSF ETW 诊断

TSF 生命周期和候选窗坐标跟踪可以通过编译选项开启，默认不进入普通构建，无需维护单独的诊断分支。该选项与独立渲染、Vello 的编译选项相互独立。

```powershell
xmake f -p windows -a x64 -m release --tsf-diagnostics=y --tests=y -y
xmake build weasel-tsf
xmake test -v --output-on-failure test-tsf-lifecycle/native
xmake installer --arch=x64 --flavor=origin --tsf-diagnostics=y
```

如需对照独立渲染路径，可同时指定 `--independent-rendering=y --vello=y`，以及可选的 `--vello-gpu=y`。便携包同样支持 `--tsf-diagnostics=y`。诊断产物在名称中附加 `-tsf-diagnostics`。恢复普通编译时使用 `--tsf-diagnostics=n`；普通安装包和便携包显式关闭该选项。

诊断构建使用 Windows TraceLogging，Provider 名称为 `RabbitIME.TsfComposition`，GUID 为 `{9f4e4338-3d96-4ad7-ae64-4bde3e78d797}`。它只在外部 ETW 会话启用后发出事件，无须改动 Rime 词库、输入方案或配置文件。事件包括组合输入和焦点的生命周期、HRESULT、布局通知、原始与修正后的光标矩形、实际候选窗矩形和呈现状态。独立呈现端现有严格模式日志会额外记录成功呈现时的 HWND 矩形。**不记录按键码、输入文字、预编辑或候选文本。** 组合生命周期诊断还记录预编辑与提交的 UTF-16 长度、写入 HRESULT、外部终止后的引擎保留决策、组合创建请求和候选更新清理；可按对象地址、组合代数与响应修订号关联事件。 原始 ETL 仍可能包含进程、线程、对象地址和屏幕坐标，应作为本地诊断资料保存。

IPC 诊断也使用同一 Provider：TSF 记录会话探测、重连和按键请求的耗时、错误码及是否接管，不包含键码。Rust 服务端记录 gate 等待、actor 排队/执行、过期请求拒绝、回包开始和完成耗时（微秒），可按进程、请求类型、会话编号及时间关联。

安装诊断构建后，完全重启需要测试的应用，或注销 Windows 会话再重新登录，以确保宿主加载新的 TSF DLL。在管理员 PowerShell 中启动有界循环采集：

```powershell
logman create trace RabbitTsfComposition -f bincirc -max 32 -ft 00:00:05 -bs 64 -nb 4 32 -p '{9f4e4338-3d96-4ad7-ae64-4bde3e78d797}' 0xFFFFFFFFFFFFFFFF 4 -o 'composition.etl' -ets
```

该会话最多保留 32 MiB，定期刷新缓冲区。发生问题时记录宿主应用、触发时刻和必要的录屏，尽快停止会话并解析，以防循环日志覆盖相关事件：

```powershell
logman stop RabbitTsfComposition -ets
tracerpt composition.etl -o composition.xml -of XML -y
```

保留原始 ETL；若继续诊断，应使用不同的日志文件名重新启动采集。在同一系统启动期间，停止或重新启动宿主应用通常无需重启 ETW 会话。重新启动 Windows 后应检查并按需重新启动采集。默认编译不包含 Provider、组合输入诊断代数、调用位置参数或额外的坐标探测；原有运行日志机制不受影响。

对系统注册、安装升级及卸载的测试使用隔离 Windows 环境或适当的测试机，避免覆盖开发者正在使用的输入法及用户词典。
