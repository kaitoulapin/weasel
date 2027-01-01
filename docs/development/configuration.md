# 配置与维护

配置系统由独立 Rust 前端配置编译器、原生 Rime 方案部署、Windows 系统注册适配器及 GPUI 界面共同组成。用户通过命令行、设置界面或 YAML 文件修改配置，三种入口最终使用相同的有效配置。

## 模块职责

| 模块 | 职责 |
| --- | --- |
| `weasel-config/src/config.rs` | 面向 CLI 和设置应用的配置 API、错误与事务范围 |
| `weasel-config/src/deployer/` | 维护互斥量、部署、用户工作区和配置读写 |
| `weasel-config/src/frontend_snapshot.rs` | 独立前端编译、依赖集合、快照及单一产物 |
| `weasel-config/src/deployer/frontend/` | 无损补丁编辑、编译验证与事务 |
| `weasel-config/src/theme.rs`、`style.rs` | 配色和全局样式的编辑、验证与写入 |
| `weasel-config/src/behavior.rs`、`experimental.rs` | 输入行为和实验渲染偏好 |
| `weasel-config/src/preferences.rs` | 当前用户目录、语言及更新等 Windows 偏好 |
| `weasel-config/src/language_profile.rs` | Windows 当前用户语言及输入法配置操作 |
| `weasel-platform/src/setup/` | 系统级 TSF 注册、DLL 安装及系统调用安全封装 |
| `weasel-config/src/bin/weasel_config/` | Clap 命令解析及命令行输出 |
| `weasel-config-ui/src/` | GPUI 配置界面、草稿管理和异步操作 |

用户侧的配置覆盖顺序见[配置文件与外观](../user/configuration.md)。配置库和引擎使用同一个有效前端判断逻辑。不存在 Rabbit 源文件时，缓存的 Rabbit 编译结果不会使扩展生效。

## 配置编译与写入

引擎相关 Rime 调用仍通过安全的 `rime-api-xbuild`。前端源文件留在原版支持的用户和共享目录中，独立 `rime-config` 编译器解析四层覆盖，新版 overlay 默认配置通过 rime-config 的 CompilePlan 类型化组装，不生成虚拟 YAML 或临时资源；旧显式引用兼容。运行时只保留当前有效配置树，缺失 Rabbit 源时编译 Weasel。设置编辑需要判断原版预设归属或迁移旧补丁时，才单独编译原版视图，不落盘。前端不再需要原生配置句柄。方案级样式及图标仍读取原生方案配置；`ConfigRead` 适配两种读取来源，Core 既有 `StyleConfig` 接口不变。

配置工具以 `yaml-edit` 无损修改直接补丁键，保留原注释、顺序及无关手写指令。重叠、重复、非法或并发修改的补丁拒绝自动写入。编译拟写入的两份源文件并验证目标值后才提交变更。标准字段写 Weasel，Rabbit 扩展及动态颜色写 Rabbit。只将当前前端的编译产物原子写入 `build/`，不修改另一前端的缓存，不伪造原生构建时间戳。

`SavedPatch::Schemes` 仍负责原生方案部署及秒级时间戳碰撞的验证重试。前端不再依赖原生增量编译或时间戳重试。为保持上游兼容性，Rime 启动时原有目录变更检测不变。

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

## 前端配置的独立热重载

前端设置仅获取配置独占锁，不进入普通 Rime 维护模式。设置工具先编译及验证源文件并保存，然后发送独立管理命令 `ReloadFrontendConfig`（`0x8100`）。Server 重新编译独立快照；没有活动组合时更新样式、通知及策略，有活动组合时保留待应用快照，直到组合结束。失败保留原有配置，不关闭引擎或重建会话。现有键事件请求和传输格式没有变化。

渲染偏好仍采用 `ReloadRenderPreferences` 原命令，模式和优先级必须与保存的值一致；渲染模式可以在输入时切换，其余同时存在的配置修改等待安全边界。切换独立渲染方式和设备时，Renderer 由监督者重新配置或重启。

Server 未运行时允许保存配置，下次启动读取。如果 IPC 不支持刷新、失败或超时，报告已保存但未确认生效，不伪装成功。

## 前端编译性能对照

2027-01-01 的 Windows x64 Release 本地 A/B 使用真实发行版 Weasel / Rabbit 配置。每组交替执行 30 轮原生前端部署与 Rust 编译及产物写入，以下为五组中位数；只比较前端，不包含词典部署或进程启动。

| 场景 | 原生 P50 / P95 | Rust P50 / P95 |
| --- | ---: | ---: |
| 源未变 | 6.66 / 8.00 ms | 1.83 / 2.30 ms |
| 补丁变更 | 20.32 / 28.75 ms | 8.74 / 16.21 ms |

单独排除读写磁盘和进程启动开销，在相同源配置及补丁的内存资源上交替编译并执行持久化语义投影 1000 次。0.1.0 虚拟 YAML 入口 P50 / P95 为 740 / 1122 μs；0.1.1 类型化编译计划为 739 / 1068 μs。两树的 YAML 输出相同。端到端变更场景包含原子写入及同步，耗时受文件系统影响，不能视为纯编译器开销。

`frontend_compiler_ab_benchmark` 为 advisory 测试，不规定绝对耗时门禁。`real_frontend_profile_native_ab` 支持指定用户和共享源目录，复制实际引用的源资源到隔离 profile 比较完整配置树，不改动真实用户数据。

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
