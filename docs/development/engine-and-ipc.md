# 输入引擎与通信

输入引擎与传统 IPC 的职责分别由 `weasel-engine`、`weasel-ipc` 和 `weasel-server` 承担。TSF 的 COM 前端仍为 C++；传统 IPC 的客户端与服务端均由 Rust 实现，服务端不依赖生产 C++ 引擎或 Server 宿主。

## Rime 会话

WeaselServer 在引擎 Actor 中创建 `weasel-engine::Frontend`。其内部持有 `EngineState`、会话样式表和前端呈现策略。

`EngineState` 包含以下所有者：

- `SessionEngine`：安全 Rime API 及引擎生命周期。
- `SessionRegistry`：IPC 会话标识和原生 Rime 会话之间的映射。
- `EnginePolicy`：按键、应用选项和会话行为。
- `Presentation`：配置中的通知策略、当前方案及主题状态。

会话标识使用非零 32 位整数，不把 Rime 会话指针直接交给 TSF。注册表保存会话相关的中英文状态、样式同步标记和活动会话。逻辑标识在当前服务进程中不重复分配，即使原生会话指针复用，也不会重新激活已失效的客户端标识。

每个会话维护自己的输入组合状态、候选信息和样式快照。Rime 的词库等共享资源仍由 Rime 管理。全局中英文状态和全局输入方案是可选的会话策略，不表示多个客户端共用一个 Rime 会话。

全局方案同步只在非组合状态下切换其他会话，避免丢失尚未上屏的预编辑内容。

## 传统 IPC 协议

传统 IPC 使用用户相关的 Windows Named Pipe，采用消息模式。服务端由 `weasel-ipc/src/server.rs` 管理。`weasel-ipc/src/client.rs` 仅声明并导出客户端模块；实现位于 `client/`：`header.rs` 是轻量控制请求入口，`transport.rs` 负责消息传输及缓冲区，`session.rs` 负责非零会话标识、重连退避及恢复策略。所有对外 ABI 集中在 `weasel-ipc/src/ffi/`：`client.rs` 为 TSF 的 CXX 接口，`server.rs` 为服务端 C ABI，`test_client.rs` 和 `test_transport.rs` 仅用于测试。`HeaderClient` 与 TSF 共用同一传输实现；`weasel.tsf.ipc_client` 命名模块（`weasel-tsf/ipc/client.ccm`）及其实现只负责 C++ 值类型投影、Rust 句柄的 RAII 生命周期与兼容回调。

WinAPI 调用与资源 RAII 封装集中在私有 `weasel-ipc/src/win32/` 中：包括 pipe 创建、连接、账户查询、访问控制、OVERLAPPED I/O、取消和激活所需系统调用。对外 C/CXX ABI 独立位于 `ffi/`。IPC 客户端、会话、服务端调度、激活协议与编解码模块禁止 unsafe。

请求头保留旧协议的 3 个小端 DWORD（12 字节）。

| 字段 | 大小 | 含义 |
| --- | --- | --- |
| `command_id` | 4 字节 | 指令 |
| `parameter` | 4 字节 | 指令参数 |
| `session_id` | 4 字节 | 客户端会话 |

回复头为一个小端 DWORD（4 字节），其后可以携带 UTF-16LE 文本协议及档案数据。

现有命令编号保持稳定，包括创建与删除会话、按键处理、组合文本提交与清除、焦点切换、光标位置、候选选择、高亮、翻页、维护和服务退出。Rabbit 增加的渲染偏好重载编号为 `0x8011`。

完整命令定义由 Rust 的 `weasel-ipc/src/frame.rs` 管理；旧 C++ 线格式保留在 `test/test-common/ipc/legacy_protocol.h` 作为独立对照夹具。未知命令保留旧行为，应答 0，而不是随意断开连接。

`test/test-common/abi/` 存放仅用于原生 A/B 测试的旧服务 ABI，C++ Server 夹具的声明在 `test/test-common/ipc/legacy-server/server.h`。生产 TSF 只依赖客户端协议，不包含旧服务的引擎绑定。

消息发送缓冲区上限为 64 KiB。历史文本协议保留该限制。回复超出容量时不能发送一个截断的候选档案；应按照既有协议只发送回复头。

## 输入处理过程

```mermaid
sequenceDiagram
    participant T as TSF 客户端
    participant I as IPC 工作线程
    participant D as Dispatcher
    participant A as 引擎 Actor
    participant E as Rime API
    T->>I: ProcessKeyEvent
    I->>D: 解析请求与会话
    D->>A: 发送有所有权的命令
    A->>E: 处理按键
    E-->>A: 处理结果、组合及候选
    A->>A: 生成旧协议回复与 UI 快照
    A-->>D: 返回有所有权的回复
    D-->>I: 释放请求协调门
    I-->>T: 写入应答
    T->>T: TSF 组合、上屏和候选交互
```

`Dispatcher` 负责命令翻译、应答值、取消和维护状态。Rime 业务处理集中于 `Frontend` 和引擎内部模块，不在管道 IO 代码中实现。

引擎 Actor 的队列有固定容量，IPC 请求可以等待完整的输入结果。桌面窗口消息通过非阻塞操作提交主题变化和托盘动作，避免在 WndProc 中等待输入或图形渲染。写入管道应答在请求协调门释放后执行。会话创建若未能成功向客户端发布，则需要回滚未发布的会话资源。

### 同步语义与异步执行

TSF 的按键回调必须在返回前确定是否接管事件。因此，原生客户端仍同步等待输入结果，而不是将按键转为无需确认的异步消息。客户端与服务端共用 RAII 重叠 I/O 基建；客户端一次读取完整消息，复用缓冲区，不启动额外工作线程或 Tokio runtime。普通请求写入与回复共用绝对期限，已发出的请求禁止重放；服务内部通过工作线程与 Actor 交换拥有所有权的请求和回复。可选独立渲染协议则由异步连接处理，并与输入协议分离。

Echo 仅用于探测当前逻辑会话身份，直接在现有 IPC 工作线程查询会话存在性快照及服务状态，不进入请求协调门或引擎 Actor，也不刷新 Rime 会话活动时间。该路径不新增后台进程。

### 调度与冷连接

服务进程保持 Normal 优先级。引擎 Actor 使用 `THREAD_PRIORITY_ABOVE_NORMAL`，处理输入相关命令的 IPC 工作线程以 RAII 守卫临时提升同一级别，处理完成后恢复原优先级。空闲工作线程、维护和退出命令不进行这种临时提升；不修改宿主应用的线程或进程优先级。

监听器预先创建一个等待连接交付的 Worker，并在交付已有连接前尽量创建下一管道实例。这样可以减少新线程首次调度的延迟与管道名称短暂消失的竞态。预创建失败时保留按需创建路径；停止监听时取消连接、释放预留实例并等待所有工作线程退出。此优化只改变服务内部调度，不改变协议或新增进程。

## 候选与样式序列化

`weasel-engine/src/response.rs` 组合完整的旧协议 UTF-16 回复。它负责状态、组合文本、候选序号和注释、内联预编辑配置等内容。

候选列表和 `ui_style`（历史 `UIStyle`）使用兼容原 Boost 宽文本档案的专用编解码。Rust 编解码位于 `weasel-core/src/archive/`，生成的样式字段顺序仍来自同一字段清单。C++ TSF 的 `weasel.tsf.response_parser` 模块继续使用 `weasel-tsf/ipc/archive_reader.cc`：Rust 解码再转换为 C++ 类型有额外分配和拷贝，Release A/B 未达到现有 C++ reader 性能，故不启用这条生产路径。保留 C++ TSF 时直接消费 C++ 类型，以避免跨语言投影开销。它不是通用 Boost.Serialization 实现。

协议字段顺序及版本仍须保持与旧客户端兼容。不应因内部结构重命名，就随意改变线上字段或用另一种序列化格式替代旧档案。Boost 只在独立兼容性测试中作为参照，正式程序不依赖 Boost.Serialization。

样式缓存维护每个会话的独立快照。服务加载有效的 Weasel 或 Rabbit 配置，处理输入方案样式、应用选项和浅色、深色调色板。在样式已经同步且未发生相关变化时，不需要重复发送完整样式档案。

独立渲染模式使用兼容的可选配置扩展字段告知 TSF 当前模式。它不会把输入协议变成 Protobuf。

## 服务维护和重连

安装、配置部署及访问用户词典数据库时，配置库可能需要暂时独占 Rime 工作区。维护通知通过输入 IPC 发送，服务进入停止或维护状态，释放对应 Rime 资源。

维护期间协调门允许必要的状态、控制和恢复操作，但不让普通输入无限排队等待部署。恢复时重新初始化 Rime，并使旧会话失效。下一次客户端连接可以创建新会话。

传统管道使用可取消的 Windows OVERLAPPED IO，服务正常退出时停止监听、等待工作线程收尾，再释放引擎 Actor。桌面线程在必要时处理 Windows 发送的窗口消息，避免停止过程中形成互相等待。

Windows 的输入方案切换和光标定位仍由 TSF 协调。本地输入 IPC 不依赖独立 Renderer。

客户端为普通请求设定 500 ms 的传输期限；创建会话可使用 3,000 ms 的期限，以允许词典和 Lua 初始化。期限覆盖请求传输，而不是每次读写分别重新计时。调度暂停和取消收尾可能使实际墙钟时间超过期限，这不是实时执行保证。

- 期限已到后不再发出新的写请求；仍尝试零等待读取已有回复。取消 I/O 后必须回收最终完成结果，若读取已成功完成，则接受属于当前请求的回复。
- 只读或可恢复操作超时不等于会话已经死亡。重新连接后先探测原会话；恢复时必要地清理已放弃的组合文本。
- 对可能已执行但未收到确认的按键、提交等变更请求，不自动重放；需要重建会话时先注销旧身份。只有尚未发出的写入在特定断管错误下可以重试一次。
- 重连采用 250 ms 起步、最多 1,000 ms 的退避，成功后复位。服务侧拒绝已失去对端的排队请求，未成功发布的新会话必须回滚。

这些措施限制异常情况下同步等待的影响，并减少超时造成的重连风暴；真正未完成的输入仍可能需要重新输入，不能宣称任何负载下都不会丢失按键。

## 服务宿主和提示窗

生产 `WeaselServer.exe` 是通过 Cargo 构建的 Rust GUI 子系统程序。其 Windows CRT 入口是 `wWinMain`，服务宿主位于 `weasel-server/src/desktop/host/`。

服务窗口保留传统的隐藏顶层窗口类和窗口标题，便于旧客户端发现和 Windows 广播消息通知。系统主题观察者、窗口所有权和 Windows 通知资源位于 `weasel-platform`，业务层通过安全接口处理状态。

服务自身的中英文状态、全半角、方案切换以及部署通知由引擎策略计算。桌面线程的 `NoticeWindow` 接收完整快照，复用候选窗排版和绘制逻辑并管理短时显示、位置和自动隐藏。

生产 Server 不需要 C++ FFI。旧 `weasel-server/src/ffi/` 保留的 ABI 只供测试特性和兼容性测试夹具使用，TSF 通过 Named Pipe 通信，并不调用 Server 的 FFI。

更多关于图形资源和 IPC 扩展的内容，请参见[独立渲染](independent-rendering.md)。
