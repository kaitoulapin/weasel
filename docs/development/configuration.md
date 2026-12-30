# 配置与维护

配置系统由 Rust 配置库、Rime 的配置编译能力、Windows 系统注册适配器及 GPUI 界面共同组成。用户通过命令行、设置界面或 YAML 文件修改配置，三种入口最终使用相同的有效配置。

## 模块职责

| 模块 | 职责 |
| --- | --- |
| `weasel-config/src/config.rs` | 面向 CLI 和设置应用的配置 API、错误与事务范围 |
| `weasel-config/src/deployer/` | 维护互斥量、部署、用户工作区和配置读写 |
| `weasel-config/src/frontend_deploy.rs` | 前端基准准备和单项 Rabbit 编译 |
| `weasel-config/src/theme.rs`、`style.rs` | 配色和全局样式的编辑、验证与写入 |
| `weasel-config/src/behavior.rs`、`experimental.rs` | 输入行为和实验渲染偏好 |
| `weasel-config/src/preferences.rs` | 当前用户目录、语言及更新等 Windows 偏好 |
| `weasel-config/src/language_profile.rs` | Windows 当前用户语言及输入法配置操作 |
| `weasel-platform/src/setup/` | 系统级 TSF 注册、DLL 安装及系统调用安全封装 |
| `weasel-config/src/bin/weasel_config/` | Clap 命令解析及命令行输出 |
| `weasel-config-ui/src/` | GPUI 配置界面、草稿管理和异步操作 |

用户侧的配置覆盖顺序见[配置文件与外观](../user/configuration.md)。配置库和引擎使用同一个有效前端判断逻辑。不存在 Rabbit 源文件时，缓存的 Rabbit 编译结果不会使扩展生效。

## 配置编译与写入

所有生产 Rime 调用均通过安全的 `rime-api-xbuild` crate，而不是直接调用 librime 原始指针或 sys crate。读取配置文本使用 `Config::string`，由安全封装将借用的原生字符串立即复制并检查 UTF-8，返回有所有权的 Rust 字符串。字体映射、主题、图标及通知配置不再经过旧的 2,047 字节固定缓冲区，设置界面也不再对这类文本施加 2,000 字节的通用截断限制。输入协议及渲染数据的独立容量边界仍然适用。

编译前先选择用户或共享目录下的原始 `weasel.yaml`，准备 `build/.rabbit/weasel-base.custom.yaml`。缓存仅在源文件字节变化时更新。Rime 负责解析 `rabbit.yaml` 中的引用及补丁操作。

配置 API 通过 Rime 的 Levers 接口读取和保存 `UserSettings`。修改配色或样式时只写入所需字段，不重新生成整份用户文件。保存后的前端编译需要验证目标值确实生效。

Rime 的依赖时间戳粒度为秒。若编译成功却仍读取到旧值，配置库可以在必要时推进补丁时间戳并重试一次。原生部署明确失败时不盲目重试，也不通过覆盖用户补丁来绕过错误。

配置修改范围由 `SavedPatch` 区分。

| 范围 | 编译操作 |
| --- | --- |
| 输入方案 | 部署 Rime 工作区 |
| 前端样式和行为 | 部署 Weasel 配置，再编译并验证 Rabbit 配置 |
| 渲染偏好 | 仅编译 Rabbit 前端配置，再通知正在运行的 Server |

其中最后一类不属于普通输入方案重新部署。

## 维护事务

配置库使用两种不同用途的互斥对象。

- 配置操作独占锁：序列化 CLI、设置界面和配置读写。
- `WeaselDeployerMutex`：协调 Server 维护状态及独占用户数据库。

读取用户配置通常只获取第一个锁。读取词典目录列表甚至不需要打开词典数据库。访问 Rime 工作区和需要修改引擎状态的操作则进入维护事务。

典型流程如下。

```mermaid
sequenceDiagram
    participant C as 配置库
    participant S as WeaselServer
    participant R as Rime 部署器
    C->>C: 获取配置独占锁和维护互斥量
    C->>S: StartMaintenance
    S->>S: 停止旧引擎及会话
    C->>R: 执行部署、同步或词典操作
    R-->>C: 返回结果，释放原生资源
    C->>C: 释放维护互斥量
    C->>S: EndMaintenance
    S->>S: 恢复服务
```

如服务未运行，某些部署操作允许直接完成。正常完成及错误路径都应释放维护互斥量并尝试恢复服务。若维护持有者被强制终止，下一次建立会话也可以根据互斥量状态尝试恢复。

尤其注意，必须在通知 Server 恢复前释放维护锁，否则服务会认为部署仍在进行，无法打开用户数据库。

## 渲染偏好的独立热重载

`experimental` 渲染设置不需要重新部署输入方案，不进入普通 Rime 维护模式。

1. 获取配置独占锁，检查 Rabbit 配置有效。
2. 修改 `rabbit.custom.yaml` 中的渲染偏好。
3. 单独编译 Rabbit 前端配置并验证已保存值。
4. 将渲染模式与进程优先级编码为 `ReloadRenderPreferences` 请求的预期参数。
5. Server 重新读取实际配置，核对模式和优先级，确认后更新渲染设置及 Renderer 监督状态。

此过程不关闭 `EngineRuntime`，也不会主动重建或清除输入会话。切换独立渲染方式和设备时，Renderer 会由监督者重新配置或重启。后续候选帧携带更新后的前端偏好。完整运行时开关和默认值见[实验渲染配置](../user/configuration.md#实验渲染配置)。独立绘制默认关闭、完全独立呈现默认关闭、Direct2D 默认优先 WARP；完全独立模式的候选窗不支持 Legacy 回退。

若 Server 未运行，配置仍可保存并在下次启动时读取。若收到明确的不匹配应答或超时，则报告失败，不将未知状态伪装成已生效。

## 设置界面与预览

设置界面使用 GPUI（图形 UI 框架）和 Fluent 风格控件。界面通过 Rust 库直接调用配置 API，后台工作由 `worker.rs` 等模块协调。

共享控件位于 `weasel-config-ui/src/fluent_components.rs` 与 `fluent_components/`，供设置窗口和主题编辑器复用，不依赖具体页面状态。设置主窗口的状态与生命周期位于 `view.rs`，导航和布局位于 `view/shell.rs`，各设置页面及操作适配器位于 `view/`。

UI 不在持有输入会话或配置数据库句柄时等待用户操作。获取样式、生成预览和应用草稿分别处理。预览需要的数据由配置库提供为安全拥有的 Rust 值。

`weasel-config-ui/src/preview.rs` 及主题编辑器负责示例输入、草稿和预览窗口生命周期，`weasel-platform` 的 `NativePreview`、`LocalCandidateRenderer`、`PanelHost` 负责实际图形资源、布局与呈现。

系统外观与无障碍设置的 WinRT 读取、颜色变更和动画偏好事件订阅统一由 `weasel-platform/src/system/appearance/settings.rs` 提供，订阅通过有界通道合并通知，RAII 自动撤销事件。设置 UI 只负责将类型化 RGB 快照投影为 GPUI 画刷、响应动效偏好及决定窗口外观；Windows 版本查询使用 `weasel_platform::system::version()`。生产配置 UI 不再直接依赖 Windows API crate，预览测试 fixture 保留原生 Win32 调用。

预览在设置进程中完成，不经过 TSF 和独立渲染 IPC。已经删除旧生产 C++ 预览适配器。其视觉数据、颜色解析、排版模型和绘制逻辑与真实候选窗共享。

本地化资源由 `weasel-core/locales/` 的 Fluent 目录生成，包含 5 种语言。系统显示语言变化、应用显示偏好和 UI 自身主题变化不应修改 Rime 输入方案。

## Windows 系统注册

应用界面的配置和系统注册是不同职责。系统注册由安装器、便携脚本及 `setup` 命令协调，必要时提升权限；不能通过普通外观或方案设置隐式重新注册组件。

当前用户的语言列表管理依赖 Windows PowerShell International 模块，通过 CLI 内嵌操作实现，从而保留精确语言标签与输入法顺序。系统注册由平台适配器封装。成功操作后核对实际保存的语言列表和输入法状态。
