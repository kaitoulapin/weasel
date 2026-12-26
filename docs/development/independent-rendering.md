# 独立渲染

独立渲染将候选窗绘制从窗口所属的进程移入 `weasel-renderer.exe`。当前实现保留 TSF 拥有候选 HWND 和最终呈现职责的边界，并兼容由 Server 自身拥有的服务通知窗口。架构设计参考了 [rime.toy](https://github.com/fxliang/rime.toy) 和 [weasel-rs](https://github.com/determ1ne/weasel-rs) 的 IPC 分层，但本项目的渲染协议及呈现链路独立维护。

独立渲染是编译时可选的实验功能。正常发行包仍使用传统 Direct2D。用户操作和构建选项见[实验渲染功能](../user/experimental.md)。

## 职责与数据流

```mermaid
flowchart LR
    subgraph OWNER["呈现端：TSF 或 Server"]
        A["候选内容、样式、状态"]
        B["测量和逻辑布局"]
        C["HWND、位置、显隐、命中"]
        A --> B
        B --> C
    end
    subgraph RENDERER["独立 Renderer"]
        I["Tokio 管道与协议"]
        D["专用图形执行线程"]
        G["Direct2D / Vello"]
        I --> D --> G
    end
    B -->|"RenderSnapshot：内容、几何、DPI"| I
    I -->|"FrameReady 与资源信息"| C
    G -->|"GPU 合成面或共享 BGRA"| C
```

呈现端掌握候选内容的测量结果、逻辑命中几何和分辨率。Renderer 仍可测量文字，并使用传入的 `host_layout` 作为兼容几何，避免远端绘制与本地命中区域不一致。

独立渲染不是让 Server 发送已绘制位图给 TSF。TSF 收到传统输入协议的候选和样式回复后，作为呈现端通过单独的渲染协议请求帧。渲染完成后，依据匹配的版本和几何进行呈现。

## 协议定义

渲染协议位于 `weasel-rs/weasel-ipc/proto/render.proto`，包名为 `rabbit.render.v1`。Cargo 构建通过 Protox 编译协议描述，再以 Prost 生成 Rust 类型。

协议字段使用编号，兼容性修改应新增字段或保留已删除字段的编号，不应重新使用旧编号。字符数据采用原始 UTF-16LE 字节序列，以保留传统前端的代码单元语义。

当前消息包括连接握手、资源协商、渲染快照、帧完成通知、呈现报告、资源释放和连接探测等。

| 标识 | 含义 |
| --- | --- |
| `StreamId` | 会话及连接、上下文、窗口和图形资源的代次 |
| `FrameId` | 当前流中的渲染版本及对应输入模型版本 |
| `RenderSnapshot` | 候选内容、状态、样式、锚点、工作区、DPI、几何和绘制状态 |
| `SurfaceOffer` | 协商得到的跨进程资源、容量及传输方式 |
| `FrameReady` | 真实绘制范围、完成版本及命中几何 |
| `SurfacePresented` | 呈现端对持久合成路径的附着确认 |

Tokio 管理渲染连接的读写、握手和超时。每个消息使用长度前缀；单包上限为 1 MiB，共享资源的像素容量上限为 64 MiB。协议验证器限制候选数量、字段长度、坐标及图形尺寸，拒绝不合法或过期的版本。

连接发生部分读写、取消或无法恢复的协议错误时，应将连接标记为失效，重新协商，而不是从不确定的消息边界继续解析。

图形执行任务不直接运行在管道异步事件循环中。专用执行线程管理设备、资源和实际绘制。呈现端使用最新请求替换过期请求，避免快速按键时无界积压候选帧。

## 进程管理

WeaselServer 根据有效的 Rabbit 渲染偏好管理 Renderer 进程。监督器使用 Job Object，支持正常停止、意外退出后的重新拉起和进程配置更新。

关闭独立模式时，不再维持该子进程。更改后端、图形接口、设备优先级或进程调度优先级时，监督者重新配置 Renderer。服务意外退出时，由操作系统的作业对象回收子进程。

直接终止 Renderer 后，服务监督者会尝试恢复它；客户端通过现有认证管道重新连接。客户端自身不负责启动 Renderer。

图形执行线程在端点建立后异步预热已配置的设备。当前 D2D 和 Vello 的兼容设备都跨短暂空闲和连接复用。空闲时适当清理 D2D 与尺寸相关的资源，不因为候选窗隐藏立即销毁设备和字体缓存。

## 图形后端

| 路径 | 渲染设备 | 传输 |
| --- | --- | --- |
| Direct2D GPU 优先 | 硬件 D3D11、Direct2D | Windows 11 及能力支持时优先持久 GPU 合成 |
| Direct2D CPU 优先 | WARP | 共享 BGRA 兼容路径 |
| Vello 自动、DX12 | wgpu、Direct3D 12 | 优先持久 GPU 合成，能力不足时共享 BGRA |
| Vello Vulkan | wgpu、Vulkan | 共享 BGRA 兼容路径 |

GPU 优先或 CPU 优先是设备初始化顺序，实际设备可能回退。持久合成失败时可以重新协商共享 BGRA，而不是因为无法直接呈现就彻底放弃独立 Renderer。

禁用传统渲染回退的选项，与持久合成到共享 BGRA 的兼容切换是不同层次的策略。严格模式关闭的是回退到原有进程内 Direct2D 的能力，不禁止独立 Renderer 内部协商可用的像素传输。

## 持久 GPU 合成

当前直接呈现模式使用 `PersistentSurface` 协商。其目标是让独立进程写入跨进程可用的 DirectComposition 合成面，呈现端将该合成面绑定到自己的候选窗视觉对象。

### Direct2D

硬件 Direct2D 在支持的 Windows 11 环境中优先采用 Composition Swapchain API。资源目标注册到 `IPresentationManager`，并使用系统确认可以复用的缓冲区。

系统负责区分仍被合成器使用的缓冲与可重新写入的缓冲。应用程序不能仅凭收到一个较新的帧完成编号，就认为旧缓冲已经被桌面合成器释放。

### Vello DX12

Vello 绘制到由 wgpu 管理的 GPU 纹理，通过公开的 DirectComposition SurfaceHandle 能力完成合成目标呈现。DX12 路径使用 GPU 处理 alpha 通道转换，并按实际帧尺寸绘制和清除容量内剩余的透明区域。Classic 的直通 alpha 输出需要转换为预乘 alpha，Sparse Strips 的已预乘像素不得重复相乘。

该路径不进行应用层 CPU 像素回读，也不要求 TSF 将共享位图重新上传到 GPU。桌面窗口管理器（DWM）和显卡驱动内部的复制或调度仍可能存在。

Vulkan 目前没有满足本项目跨进程呈现边界的稳定公开合成接口。因此，当前实现保留共享 BGRA 路径，而不是自行加入额外的 unsafe HAL 互操作。不能将普通 Vulkan HWND Surface 或单进程透明窗口示例的能力直接视为本项目的跨进程呈现能力。

### 容量和版本

合成面具有经过协商的有界容量。只要新帧落在这一容量内，呈现端保持已附着的视觉对象，减少候选窗宽高变化时的资源重建。

超出容量时，先保留旧连接和旧合成面，待新资源就绪并匹配正确版本后再完成替换。收到 `FrameReady` 或 `SurfacePresented` 不代表显示器已经完成扫描输出，它们分别表示绘制提交及呈现端附着。

已经附着的合成面可能在一条新帧元数据到达 UI 线程之前更新。因此，与旧几何不一致的待呈现帧必须限制指针操作，以免用户点击到已经变化的候选项。

## 共享 BGRA 兼容路径

兼容路径使用两组共享像素槽。渲染器将实际候选帧的预乘 BGRA 数据复制到协商的共享资源，呈现端读取对应新帧并执行本地呈现。

共享资源容量采用有界的分桶策略，减少候选文字轻微变化引起的重新建立连接。帧新旧、大小、行步长、槽可用状态及释放条件均须验证。

持久 GPU 合成有独立的原生缓冲退休机制，不借用共享 BGRA 的槽释放协议来推断 GPU 缓冲寿命。

## 对端认证和句柄传递

独立管道的名称包含当前用户 SID 和 Windows 会话标识。客户端验证管道对端 PID、会话及已注册安装目录中的 Renderer 路径，服务端核验请求进程的身份。

共享句柄必须经过认证的对端进程协商，不能直接将其他进程的 HANDLE 数值当作本地有效句柄。

正常情况下，资源拥有者把所需的读取句柄复制到呈现端进程（Push）。如果渲染端不能向较高完整性级别的呈现进程复制句柄，则协商读取方主动获取句柄（Pull）。呈现端只有具备经过身份验证的对端进程复制权限时才能声明支持 Pull。

```mermaid
sequenceDiagram
    participant T as 呈现端
    participant R as Renderer
    T->>R: Connect（支持 Pull）
    R->>R: 认证对端及权限
    R->>T: Offer（只读源句柄）
    T->>T: 从已认证进程复制只读句柄
    T->>R: HandlesAcquired（流标识）
    R->>T: HandlesConfirmed（流标识）
    R->>R: 释放导出句柄
    T->>R: RenderSnapshot
    R-->>T: FrameReady
```

双方在确认流标识前保持有关句柄的所有权。失败、超时或连接中止时释放资源。该方案不需要为了兼容较高权限的前台应用而放宽整个 Renderer 的系统访问权限。

## Vello 算法与资源策略

Vello 使用当前 `weasel-render` 固定的 Vello Classic 0.12.1 和 wgpu 30.0.2 接口。实验性的 Vello GPU 0.5.0（原 Hybrid）也使用相同版本系列的 wgpu，依赖 glifo 处理字形渲染。

Vello Classic 主要通过 GPU 计算完成光栅化，具有为较大场景准备的固定工作缓冲区。Vello GPU 使用 Sparse Strips 算法，在 CPU 侧承担部分图形预处理并按需分配 GPU 资源。CPU 侧图形预处理不等于把 GPU 渲染结果回读到 CPU。

当前资源管理措施如下。

- 复用有界的中间纹理和已完成映射的回读缓冲区，减少连续小场景的分配开销。回读失败时不复用失效缓冲。
- 复用 Sparse 场景的 CPU 内存，高开销的场景不会无限保留。
- Sparse DX12 和 Vulkan 默认使用 4 MiB～16 MiB 的细粒度内存分配块。Classic 保留现有的分配策略。
- Sparse DX12 将非采样器绑定描述符容量限制为 32,768，避免为小型候选窗提前分配百万级描述符。
- Vello GPU 实验构建尝试共享由 DirectWrite 安全持有的系统字体数据，减少重复复制。非本地字体加载器或指定兼容选项时仍使用独立字节副本。
- 设备及管线在短暂空闲期间保持常驻，优先保障首次输入与重连体验。

Vello 与 Direct2D 的 GPU 接口、管线缓存及默认内存策略不同，不能仅凭候选窗像素面积推断设备总内存。性能应通过同一场景、同一机器、同一测量边界对照。

## 实现位置

| 职责 | 代码 |
| --- | --- |
| 协议与帧校验 | `weasel-ipc/proto/render.proto`、`weasel-ipc/src/render/` |
| 进程身份及呈现适配 | `weasel-platform/src/graphics/remote/` |
| 独立图形执行及传输实现 | `weasel-platform/src/graphics/vello_draw/independent/` |
| Vello 后端与资源策略 | `weasel-render/src/vello_backend/` |
| 进程监督 | `weasel-platform/src/process/renderer.rs` |
| 独立进程入口 | `weasel-renderer/src/main.rs` |
| 状态报告 | `weasel-platform/src/render_diagnostics.rs` |

开发阶段应使用隔离 Renderer 和真实呈现端测试，包括不同设备、图形资源容量、候选页交互、透明度、DPI、权限协商及异常退出。命令见[测试与诊断](testing.md)。
