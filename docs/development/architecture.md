# 项目架构

本项目是上游小狼毫（Weasel）的 Rust 移植版，包含上游尚未收录的修复和扩展。项目在自身所支持的平台范围内，对上游已有协议、配置和用户数据保持单向向后兼容，但不保证支持上游的全部目标平台。上游不保证能够识别本项目的专有扩展，兼容性也不要求行为完全一致。

项目将输入引擎、配置管理、候选窗渲染和 Windows 文本服务分别封装，保留小狼毫的系统注册和输入 IPC 协议，便于在迁移期间验证行为一致性。

应用服务、设置程序、配置工具、独立渲染进程及传统输入 IPC 客户端均使用 Rust。注入 Windows 应用进程的 TSF 前端仍使用 C++23，负责 Windows COM、文本编辑、原生适配和旧响应解析。原有 C++ Server 宿主已移除。

## 运行时进程

| 组件 | 所在进程 | 职责 |
| --- | --- | --- |
| `weasel*.dll` | 前台应用进程 | TSF、按键事件、文本组合与上屏、光标与焦点信息；传统和分离路径的候选窗宿主、呈现和交互 |
| `WeaselServer.exe` | 独立服务进程 | Rime 生命周期与会话、输入 IPC、托盘、服务提示窗、更新检查 |
| `weasel-config.exe` | 按需启动的命令行进程 | 配置、部署、同步、词典操作、系统注册和安装辅助 |
| `weasel-config-ui.exe` | 独立设置进程 | 图形设置、配置草稿、词典操作、配色和布局预览 |
| `weasel-renderer.exe` | 可选独立渲染进程 | 图形设备、候选帧绘制；分离路径的跨进程图形资源管理，完全独立路径的 HWND、布局、呈现和命中处理 |
| `rime.dll` | 由需要 Rime 的进程加载 | Rime 算法、输入方案、词典和配置编译 |

独立渲染进程只在支持该功能的构建中存在。它由 WeaselServer 管理，不承担输入法会话或算法引擎工作。TSF 不启动独立渲染进程。

候选窗有三种运行时路径。正式发行包只提供第一种，实验包允许选择后两种。

| 路径 | 布局和命中 | 绘制 | 可见 HWND 和呈现 | 传统回退 |
| --- | --- | --- | --- | --- |
| 传统 Direct2D（默认） | TSF | TSF | TSF | 不适用 |
| 独立绘制、宿主呈现 | TSF；Renderer 复用其几何 | Renderer | TSF | 可选 |
| 完全独立呈现 | Renderer | Renderer | Renderer | 无 |

完全独立呈现只移动候选窗职责，不移动 TSF 文本编辑、Rime 会话或按键处理。独立 Direct2D 默认优先 WARP，用户仍可显式选择硬件设备优先。

配置命令行和设置界面都链接同一个 Rust 配置库。因此，设置界面不是命令行工具的外壳，也不需要解析其控制台输出。

## 数据流

以下图示区分同步的输入处理和可选的独立候选窗渲染。

```mermaid
flowchart TD
    OS["Windows TSF / 应用"]
    subgraph TIP["应用进程"]
        T["WeaselTSF（C++23）"]
        C["weasel-ipc 客户端（Rust / CXX）"]
        P["传统、分离：Rust 候选窗控制器 / HWND / 交互和呈现"]
        L["传统 Direct2D 绘制（Rust）"]
        O["完全独立：光标、焦点、隐藏消息窗口"]
        T --> C
        T --> P
        P --> L
        T --> O
    end
    subgraph SERVER["WeaselServer（Rust）"]
        S["weasel-ipc：监听器 / 连接 Worker"]
        D["Dispatcher：请求协调"]
        P1["会话存在性快照 / 服务状态"]
        A["引擎 Actor"]
        E["weasel-engine：会话、样式和回复"]
        U["桌面线程：托盘、服务提示窗"]
        V["Renderer 进程监督"]
        S --> D --> A --> E
        S <-->|"Echo：只读探测"| P1
        E -->|"发布会话存在性"| P1
        D -->|"维护状态"| P1
        E -->|"UI 值快照"| U
    end
    API["rime-api（安全 Rust API）"]
    R["librime"]
    OS <--> T
    C <-->|"同步 Named Pipe：键事件、会话、候选数据"| S
    E <--> API <--> R
    subgraph RENDERER["weasel-renderer（可选）"]
        Q["Protobuf 接收和 IPC"]
        G["分离：图形执行线程 Direct2D / Vello"]
        H["完全独立：STA、HWND、布局、Direct2D / Vello、命中"]
        Q --> G
        Q --> H
    end
    P <-->|"分离：快照、句柄和帧确认"| Q
    O <-->|"完全独立：模型、位置、生命周期、候选操作"| Q
    U <-->|"分离模式的服务提示窗"| Q
    V -->|"启动、监控和停止"| Q
    subgraph CONFIG["配置进程"]
        CLI["weasel-config 命令行"]
        UI["weasel-config-ui"]
        CFG["weasel-config 库"]
        PR["进程内候选预览"]
        CLI --> CFG
        UI --> CFG
        UI --> PR
    end
    CFG -->|"维护 / 前端偏好重载"| S
    CFG --> API
```

按键处理需要同步返回是否接管事件、组合文本和上屏结果。原生输入客户端使用有期限的同步事务；服务端通过连接 Worker 和引擎 Actor 解耦执行，Echo 绕过引擎队列。独立候选窗的绘制则可异步执行，不必等待绘制完成再传递按键结果。输入 IPC 并非端到端异步。

独立路径下，传统输入 IPC 仍然由 Server 和 TSF 交换会话数据。分离模式中，Protobuf 通信发生在宿主呈现端与 Renderer 之间，Server 通知窗也可以使用该路径。完全独立模式中，TSF 向 Renderer 发送候选模型、光标、焦点及生命周期值，接收版本匹配的候选操作，不跨进程传输像素或图形句柄；Server 的短时通知窗仍留在服务进程内呈现。渲染 IPC 不替代输入 IPC，也不由 `weasel-engine` 解析。

设置应用在进程内构造示例候选快照并调用相同的排版、绘制库，不连接独立 Renderer 来生成预览。

## Rust 工作区

Rust 源码统一位于 `weasel-rs\` 下，使用 Rust 2024 Edition。各 crate 的职责如下。

| crate | 职责 |
| --- | --- |
| `weasel-core` | 样式、颜色、候选帧、几何、事件、协议兼容档案及共享本地化 |
| `weasel-engine` | Rime 会话所有权、输入策略、样式缓存、服务状态、通知决策和回复生成 |
| `weasel-ipc` | 传统输入管道、消息编解码、独立渲染协议和设置单实例激活通信 |
| `weasel-server` | 请求协调、引擎 Actor、Windows 服务宿主、托盘和 Renderer 监督接入 |
| `weasel-render` | 后端无关布局编排、测量接口、窗口状态和可选 Vello 绘制逻辑 |
| `weasel-platform` | Win32、COM、注册表、系统注册、DPI、DirectWrite、Direct2D、DirectComposition 及跨进程呈现 |
| `weasel-renderer` | 独立渲染进程入口，调用平台层的渲染服务 |
| `weasel-config` | 配置 API、前端部署、用户词典、维护事务与 CLI |
| `weasel-config-ui` | GPUI 设置应用、界面交互、编辑器和预览适配 |
| `weasel-resource-build` | Windows 版本资源、图标和资源目录生成 |
| `weasel-core/localization-build` | 共享本地化资源生成 |

算法引擎与配置工具均通过 `rime-api-xbuild` 调用 librime。该 API crate 封装了原生 C ABI 的资源所有权和生命周期；应用层不直接依赖 `librime-sys-xbuild`。

### Windows 平台适配层

`weasel-platform/src/` 按 Windows 资源及呈现职责组织，不引入新的抽象或后台进程：

- `graphics/`：`device.rs` 管理共享 DirectX 设备和工厂，`surface.rs` 管理交换链与合成资源，`window.rs` 管理每个 HWND 的图形生命周期；Direct2D、Vello、DirectWrite 文本及字体捕获各有独立模块。`independent/` 持有独立渲染服务、窗口所有权和后端执行，`remote/` 持有宿主侧连接及协议值投影。
- `window/`：通用窗口、候选窗、通知、预览、桌面取色及同线程 DPI 上下文。候选窗的类注册和消息分发与窗口状态分开。
- `process/`：COM apartment、命名对象、线程优先级及 Renderer 进程监督；`desktop/` 管理桌面初始化、托盘、Shell。
- `system/appearance/`：设置应用及服务端分别使用自身的 WinRT 投影和订阅，避免混淆颜色回退或事件生命周期。
- `diagnostics/` 和 `logging/` 分别负责 ETW、实际呈现状态和日志队列、轮转；`ffi/` 集中 CXX 契约，具体资源实现保留在其责任模块中。

原有公开 Rust 路径仍通过重导出兼容。IPC 核心协议和管道传输在 `weasel-ipc`；平台层只在独立渲染或原生桥接 feature 下依赖该 crate，保持单向依赖。

## C++ 和 Rust 的边界

仍需保留的 C++ 生产代码集中在以下目录。

- `weasel-tsf/`：Windows TSF 原生适配层。内部按职责分为 `com/`、`composition/`、`input/`、`candidate/`、`display_attribute/`、`language_bar/`、`diagnostics/`，ARM64X 转发器位于 `arm64x_wrapper/`。
- `weasel-tsf/ipc/`：TSF 的 CXX 客户端适配、旧协议响应读取和兼容投影；管道传输及会话策略由 `weasel-ipc` 管理。
- `weasel-tsf/ui/`：TSF 侧 UI 外观适配、旧调用入口、CXX 转接和窗口事件协调。
- `weasel-tsf/common/`：共享的 C++ 模块和 Windows 辅助接口。

TSF 的响应解析、档案读取、原生 IPC 客户端、候选 UI facade 和样式投影分别使用命名模块。响应解析器使用实例级类型化动作位集，直接将固定协议字段分发到调用方的可选输出对象；不再持有全局可变工厂表或为每项动作分配多态对象。原根目录 `include/` 已移除；其余文本头文件与各自的实现相邻。IPC 的原生值模型与按键结构仍为共享头文件，UI 的 panel callback 仍使用 CXX 所需的全局类型声明，避免为模块化增加额外的 ABI 桥接层。跨语言字段清单归 `weasel-rs/weasel-core/`，资源 ID 归 `resource/`，旧协议和仅测试使用的 ABI 归相应测试夹具。

TSF 主体采用 C++23 命名模块 `weasel.tsf`，由 service、candidate、language_bar、compartment 和 edit_session 接口分区组成；实现单元保留各自的目录。COM 注册和显示属性、响应解析器、UI 类型投影分别使用独立模块。Windows SDK、ETW 宏与生成的 CXX 契约仍使用文本包含，不将 C++ 模块作为 DLL 对外 ABI。

`weasel-tsf-input` 单独构建 Windows 到 Rime 键码转换与键盘确认状态模块，旧 IPC 的紧凑按键结构仍使用共享文本头文件。`weasel-tsf-state` 单独构建重连退避、组合生命周期与候选发布状态模块；TSF 服务仅持有这些状态对象。组合引用替换仍保留旧 COM 对象直至新状态和诊断写入完成，候选发布继续验证文档和版本。

候选窗布局、绘制模型、图形资源、呈现控制器和输入交互均由 Rust 实现。C++ 侧仅保留 TSF COM 对象、模型值投影与回调适配契约，不再维护生产候选窗状态机。旧实现仅在差分测试中保留。

原有 `WeaselIPCServer/` 和 `weasel-rs-native/server/` 已从生产构建移除。旧引擎和管道的兼容性夹具位于 `test/test-common/engine-fixture/` 与 `test/test-common/ipc/`，包括历史 C++ 客户端及服务端。Server 和 Engine 的 FFI 仅在显式测试特性下编译。

## 线程所有权

- Server 的引擎 Actor 在同一线程上创建、使用和释放 `EngineRuntime`。
- Server 桌面线程独立拥有服务窗口、托盘、通知窗口及其 Windows 图形资源。
- IPC 监听器预留一个等待连接的 Worker，并尽量提前创建下一管道实例。连接工作线程传递有所有权的命令与快照，不持有可变 Rime 引用。
- 引擎 Actor 和处理输入请求的 IPC 工作线程使用 Above Normal 线程优先级；后者只在相应请求期间提升。服务进程和宿主应用的优先级不变。
- WinSparkle 由独立更新线程持有，初始化、手动检查和清理不在桌面消息循环执行。
- Server 与 Renderer 各自持有 tracing 的有界异步日志写入者；TSF 侧渲染客户端只向有界队列提交诊断事件，由已有的渲染连接工作回调写盘，不在宿主初始化全局日志订阅器。
- 独立 Renderer 的异步管道连接与实际图形执行线程分离。分离模式由专用图形执行线程管理设备；完全独立模式在专用 STA 管理 HWND、设备、布局、绘制和交互。
- 设置应用在后台执行配置事务，界面线程保留窗口所有权，并负责展示结果。

线程之间传递值、句柄所有权或明确的同步消息，而不是共享可以任意跨线程访问的 COM、Rime 或 HWND 对象。

## 继续阅读

- [输入引擎与通信](engine-and-ipc.md)
- [候选窗与布局](rendering.md)
- [独立渲染](independent-rendering.md)
- [配置与维护](configuration.md)
- [安全与资源所有权](safety.md)
