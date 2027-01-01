# 小狼毫共享核心库

`weasel-core` 是输入引擎、候选窗、配置工具及原生 TSF 共用的 Rust 库。Xmake 通过 Cargo 为 x86、x64 和 ARM64 构建相应归档，使用 MSVC 目标三元组。

## 模块职责

| 模块 | 职责 |
| --- | --- |
| `src/style/` | 类型化样式读取、颜色、字体回退和布局参数归一化 |
| `src/candidate/frame.rs` | 候选帧与文本、样式和呈现几何的共享模型 |
| `src/candidate/layout.rs` | 候选项布局、尺寸和矩形计算 |
| `src/candidate/chrome.rs` | 预编辑与辅助文本、翻页按钮、状态图标、高亮标记、边距、阴影和圆角等公共几何 |
| `src/candidate/label.rs`、`path.rs` | 有界标签格式化与跨后端共用圆角路径 |
| `src/candidate/position.rs`、`scene.rs` | 候选窗位置与有序绘制场景 |
| `src/archive.rs`、`src/archive/` | 旧 Boost 宽文本档案的专用兼容编解码器 |
| `src/ffi/` | 与原生适配层交换必要的值类型和 C/CXX 接口 |
| `src/localization.rs`、`locales/` | 共享应用本地化 |

候选窗核心模块不持有 HWND、图形设备或 Rime 会话，计算模块显式禁止 unsafe。平台侧负责原生资源、字形测量和实际绘制。Rust 引擎直接调用类型化样式 API；旧样式对照夹具使用 `src/ffi/style.rs` 的私有 C ABI，由 C++ 侧负责原始配置、样式和缓冲区所有权。

档案编解码器保持旧 IPC 线格式，不实现通用 Boost.Serialization。Boost 只作为独立测试参照；生产 C++ TSF 使用本地旧协议响应解析器，避免额外的跨语言数据投影开销。

## 测试

在仓库根目录运行：

```powershell
cargo test --manifest-path weasel-rs/weasel-core/Cargo.toml --locked
xmake build test-rust-style
xmake test test-rust-style/native
```

- [项目架构](../../docs/development/architecture.md)
- [候选窗与布局](../../docs/development/rendering.md)
- [输入引擎与通信](../../docs/development/engine-and-ipc.md)
- [测试与诊断](../../docs/development/testing.md)
