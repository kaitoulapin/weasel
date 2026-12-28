# 实验渲染功能

实验渲染提供可选的候选窗绘制后端。默认发行包使用传统 Direct2D 路径，保持输入法的原有呈现方式。

实验功能主要用于验证新的进程结构和图形后端。目前不保证与传统路径完全相同的首次显示延迟、内存占用或全部应用兼容性。配置项保存于 `rabbit.custom.yaml`，与 Rime 输入方案分开。

## 获取实验版

实验版需要在构建时开启相应选项。可以从[滚动 Nightly](https://github.com/kaitoulapin/weasel/releases/tag/latest) 下载文件名包含 `-independent-vello-gpu` 的 x64 安装包或便携包。普通发行包不包含独立渲染进程，也不显示实验功能页。

以下命令构建包含独立渲染和 Vello Classic 的 x64 Origin 安装包。

```powershell
xmake installer --arch=x64 --flavor=origin --independent-rendering=y --vello=y
```

若要使用 Vello GPU（原 Vello Hybrid，采用 Sparse Strips 算法），增加 `--vello-gpu=y`。

```powershell
xmake installer --arch=x64 --flavor=origin --independent-rendering=y --vello=y --vello-gpu=y
```

两个 Vello 算法以编译产物区分，不是设置界面中两个独立的选择项。Vello GPU 实验包使用特定文件后缀 `-independent-vello-gpu`。配置界面仍显示 Vello。

构建选项及产物命名见[构建与发布](../development/build.md)。

## 独立渲染模式

在设置界面的“实验功能”页面，开启“独立渲染模式”。

传统模式在 TSF 所在应用进程内完成候选窗绘制与呈现。独立模式由 WeaselServer 管理 `weasel-renderer.exe`，专门负责候选帧绘制。TSF 保留候选窗 HWND、光标定位、显隐、鼠标交互及最终呈现职责。这是默认的独立模式；实验选项也可以将窗口及呈现移入 Renderer。

开启后可以选择下列渲染后端。

| 后端 | 特点 |
| --- | --- |
| Direct2D（默认） | 利用 Windows 自带的 Direct2D 和 DirectWrite，支持硬件 GPU 与 WARP 软件图形设备 |
| Vello | 使用 Vello 和 wgpu 绘制候选帧，可选择 Direct3D 12 或 Vulkan |

Direct2D 在独立模式中可以选择 CPU 优先（WARP，默认）或 GPU 优先。已有的显式设备偏好保持不变。这是设备初始化顺序，不代表另一个设备永远不可用。传统 Direct2D 仍保持自己的 WARP 优先策略。

选择 Vello 时，可以在自动、Direct3D 12（DX12）和 Vulkan 之间选择图形接口。自动模式允许后端择取支持的接口。显式选择限制 Vello 设备所使用的接口。

## 独立窗口呈现（实验）

开启独立渲染后，可以额外开启“完全独立呈现”。Renderer 自行创建不抢占焦点的候选窗，负责布局、绘制、呈现和鼠标命中处理；TSF 只发送输入模型、光标位置及生命周期信息，并执行返回的候选操作。

该选项默认关闭。完全独立候选窗不支持自动回退到 TSF 内绘制，Renderer 暂时不可用时隐藏候选窗，但 Rime 仍处理输入，重连后恢复呈现。遇到兼容性问题，可以关闭完全独立呈现，恢复分离模式。此功能不会修改宿主的 UI-less 约定，也不能保证在独占全屏游戏中显示候选窗。

可以使用命令行调整：

```powershell
weasel-config experimental renderer-owned-presentation set true
```

## 禁用渲染回退

此选项只适用于分离绘制、宿主呈现模式。该模式默认允许在独立渲染失败时回退到传统 Direct2D，以优先保证输入法可用。开启完全独立呈现后，设置页面隐藏此选项，完全独立候选窗始终不回退到 TSF 内绘制。

“禁用渲染回退”仅用于诊断和性能测试。开启后，如果独立渲染器不可用或尚未提供可呈现的帧，候选窗可能不显示。此时不能仅凭是否看到候选窗判断 Rime 是否仍在正常处理按键。

分离模式日常使用遇到异常时，请先关闭此项，或直接关闭独立渲染模式。完全独立模式出现异常时，可关闭完全独立呈现选项；Renderer 内部的图形设备或 BGRA 兼容回读机制不受此选项影响。

## 图形设备与内存

原有独立渲染路径的图形设备在渲染进程启动后预热，并在会话切换和空闲期间保持常驻，避免每次首次输入都重新创建设备。切换后端或发生实际设备故障时才根据需要重建资源。实验窗口宿主同样在进程启动后预热其自身设备和 Vello 工作管线，不另外启动旧路径的图形执行器。

Vello Classic 的固定 GPU 工作缓冲区较大。Vello GPU 使用不同算法和更细粒度的资源策略，有机会降低小场景的显存和内存占用，但仍有驱动、字体、图形设备和管线开销，不能保证等同于 Direct2D。

集成显卡使用共享系统内存。任务管理器显示的进程内存、私有提交和共享 GPU 内存属于不同统计口径，不应直接相加。

Direct2D 硬件路径和 Vello DX12 在支持的设备及系统环境下使用 DirectComposition 呈现，避免应用程序把绘制像素回读到 CPU。完全独立 Direct2D 的 WARP 和硬件路径都直接绘制到本进程的交换链，无需应用层回读或跨进程传输像素。完全独立呈现中的 Vello Vulkan 优先尝试原生 Vulkan 窗口交换链及 DWM 透明合成，兼容性不足时回退到原有 BGRA 回读。原有分离模式的 WARP、Vulkan 和兼容路径仍使用共享 BGRA 像素传输。实际可用的呈现路径由设备、系统和协商结果决定。

## 渲染器进程优先级

独立模式可以选择以下进程调度优先级。

| 选项 | 含义 |
| --- | --- |
| 普通（Normal） | Windows 默认调度级别 |
| 高于普通（Above Normal） | 默认值，降低高 CPU 负载下渲染线程的调度等待 |
| 高（High） | 进一步提高优先级，可能影响其他应用 |

不提供实时（Realtime）优先级。该级别可能挤占系统关键线程，尤其不适合 CPU 软件渲染的输入法工作负载。

修改渲染器优先级会使独立渲染进程自动重启。该设置不更改 WeaselServer 或前台宿主进程的优先级。

## 确认实际使用的后端

选择一个后端后，调出候选窗，再查看实验功能页中的“实际候选窗渲染器”。状态显示最近一次实际呈现的结果，与配置选中的后端是不同概念。实际绘制设备单独显示：WARP 使用 CPU 绘制，但完全独立呈现仍使用 DirectComposition；硬件 GPU 也可能使用回读路径。CLI 状态同样提供 `drawing_device` 字段。

也可以运行以下命令。

```powershell
weasel-config experimental status
```

| 常见状态 | 含义 |
| --- | --- |
| `unavailable` 或 `pending` | 诊断数据不可用，或正在等待候选窗帧 |
| `d2d` | 传统 Direct2D |
| `d2d-fallback` | 独立路径不可用，回退至 Direct2D |
| `d2d-independent-composition` | 独立 Direct2D，DirectComposition 呈现 |
| `d2d-independent` | 独立 Direct2D，共享像素回读路径 |
| `vello-dx12-composition` | Vello DX12，DirectComposition 呈现 |
| `vello-dx12-readback` | Vello DX12，兼容回读 |
| `vello-vulkan-composition` | Vello Vulkan，原生呈现（完全独立模式） |
| `vello-vulkan-readback` | Vello Vulkan，兼容回读 |
| `failed` | 渲染失败 |

如果有活动的独立渲染器，诊断还可显示实际进程优先级及后端说明。实际绘制设备可能为 CPU（WARP）、硬件 GPU 或 CPU（软件渲染）；设备无法识别时不显示推测结果。Vello 的算法名称（Classic 或 Sparse Strips）及兼容回读的失败原因可出现在后端详情中。

等待状态不保证当前正在绘制，也不表示输入引擎已停止。请结合一次真实候选窗呈现判断。

## 使用命令行修改

例如，开启独立渲染并选择 Vello DX12：

```powershell
weasel-config experimental independent-rendering set true
weasel-config experimental render-backend set vello
weasel-config experimental vello-gpu-backend set dx12
weasel-config experimental renderer-priority set above-normal
```

切换为独立 Direct2D 的 WARP 优先路径：

```powershell
weasel-config experimental render-backend set d2d
weasel-config experimental d2d-device-preference set cpu-first
```

恢复传统模式：

```powershell
weasel-config experimental disable-render-fallback set false
weasel-config experimental independent-rendering set false
```

独立模式的设备、优先级和回退设置要求先开启独立渲染。配置工具会验证 Rabbit 配置可用性，并保存设置、仅编译 Rabbit 前端配置，再通过 IPC 通知运行中的 WeaselServer 更新渲染偏好。这个过程不需要重新部署输入方案，也不会主动结束现有 Rime 会话。

## 反馈异常

记录实际呈现状态、是否禁用回退、所选设备及应用程序。重点区分候选窗不出现、候选窗闪烁、输入字符无法上屏、切换窗口失去组合状态等不同问题。

对于正式发行包，不需要打开实验功能也能正常输入。若体验不达预期，建议先恢复传统模式。开发者诊断说明见[测试与诊断](../development/testing.md)。
