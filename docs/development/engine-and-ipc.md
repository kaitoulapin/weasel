# 输入引擎与通信

输入引擎与传统 IPC 的职责分别由 `weasel-engine`、`weasel-ipc` 和 `weasel-server` 承担。原有的 C++ TSF 仍是输入客户端，服务端已经不依赖生产 C++ 引擎或 Server 宿主。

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

传统 IPC 使用用户相关的 Windows Named Pipe，采用消息模式。管道由 `weasel-ipc/src/server.rs` 管理，原生客户端位于 `WeaselIPC/`，Rust 客户端位于 `weasel-ipc/src/client.rs`。

请求头保留旧协议的 3 个小端 DWORD（12 字节）。

| 字段 | 大小 | 含义 |
| --- | --- | --- |
| `command_id` | 4 字节 | 指令 |
| `parameter` | 4 字节 | 指令参数 |
| `session_id` | 4 字节 | 客户端会话 |

回复头为一个小端 DWORD（4 字节），其后可以携带 UTF-16LE 文本协议及档案数据。

现有命令编号保持稳定，包括创建与删除会话、按键处理、组合文本提交与清除、焦点切换、光标位置、候选选择、高亮、翻页、维护和服务退出。Rabbit 增加的渲染偏好重载编号为 `0x8011`。

完整命令定义见 `weasel-ipc/src/frame.rs` 和原生头文件 `include/WeaselIPC.h`。未知命令保留旧行为，应答 0，而不是随意断开连接。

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

## 候选与样式序列化

`weasel-engine/src/response.rs` 组合完整的旧协议 UTF-16 回复。它负责状态、组合文本、候选序号和注释、内联预编辑配置等内容。

候选列表和 `UIStyle` 使用兼容原 Boost 宽文本档案的专用编解码。Rust 编码位于 `weasel-core/src/archive.rs`，C++ 解码位于 `WeaselIPC/archive_reader.cc`。它不是通用 Boost.Serialization 实现。

协议字段顺序及版本仍须保持与旧客户端兼容。不应因内部结构重命名，就随意改变线上字段或用另一种序列化格式替代旧档案。Boost 只在独立兼容性测试中作为参照，正式程序不依赖 Boost.Serialization。

样式缓存维护每个会话的独立快照。服务加载有效的 Weasel 或 Rabbit 配置，处理输入方案样式、应用选项和浅色、深色调色板。在样式已经同步且未发生相关变化时，不需要重复发送完整样式档案。

独立渲染模式使用兼容的可选配置扩展字段告知 TSF 当前模式。它不会把输入协议变成 Protobuf。

## 服务维护和重连

安装、配置部署及访问用户词典数据库时，配置库可能需要暂时独占 Rime 工作区。维护通知通过输入 IPC 发送，服务进入停止或维护状态，释放对应 Rime 资源。

维护期间协调门允许必要的状态、控制和恢复操作，但不让普通输入无限排队等待部署。恢复时重新初始化 Rime，并使旧会话失效。下一次客户端连接可以创建新会话。

传统管道使用可取消的 Windows OVERLAPPED IO，服务正常退出时停止监听、等待工作线程收尾，再释放引擎 Actor。桌面线程在必要时处理 Windows 发送的窗口消息，避免停止过程中形成互相等待。

Windows 的输入方案切换和光标定位仍由 TSF 协调。如果客户端失去连接，客户端负责按照现有连接策略恢复服务。本地输入 IPC 不依赖独立 Renderer。

## 服务宿主和提示窗

生产 `WeaselServer.exe` 是通过 Cargo 构建的 Rust GUI 子系统程序。其 Windows CRT 入口是 `wWinMain`，服务宿主位于 `weasel-server/src/desktop/host/`。

服务窗口保留传统的隐藏顶层窗口类和窗口标题，便于旧客户端发现和 Windows 广播消息通知。系统主题观察者、窗口所有权和 Windows 通知资源位于 `weasel-platform`，业务层通过安全接口处理状态。

服务自身的中英文状态、全半角、方案切换以及部署通知由引擎策略计算。桌面线程的 `NoticeWindow` 接收完整快照，复用候选窗排版和绘制逻辑并管理短时显示、位置和自动隐藏。

生产 Server 不需要 C++ FFI。旧 `weasel-server/src/ffi/` 保留的 ABI 只供测试特性和兼容性测试夹具使用，TSF 通过 Named Pipe 通信，并不调用 Server 的 FFI。

更多关于图形资源和 IPC 扩展的内容，请参见[独立渲染](independent-rendering.md)。
