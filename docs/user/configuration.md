# 配置文件与外观

小狼毫沿用 Rime 的 YAML 配置机制，并将自身的扩展配置与原版小狼毫配置分开。日常修改应写入用户数据目录中的 `*.custom.yaml` 文件，而不是直接编辑程序目录中的共享资源或编译结果。

## 配置文件

安装目录的 `data\` 存放预装资源。用户数据目录默认为 `%APPDATA%\Rime`，便携版默认为程序目录中的 `userdata\`。可以通过设置界面或 `weasel-config folder path user` 查询当前实际位置。

| 文件 | 用途 |
| --- | --- |
| `weasel.yaml` | 原版兼容的前端默认配置 |
| `rabbit.yaml` | Rabbit 默认样式和专有功能的配置入口 |
| `weasel.custom.yaml` | 用户的通用前端配置补丁 |
| `rabbit.custom.yaml` | 用户的 Rabbit 专有配置补丁 |
| `default.custom.yaml` | 用户的全局输入方案、切换器等 Rime 配置补丁 |

修改输入方案本身时，可以使用 `<方案 ID>.custom.yaml`。Rime 负责输入方案、词典和补丁的解析。前端配置负责候选窗、通知和 Windows 输入法相关行为，并不替代输入方案配置。

## 配置覆盖顺序

Rabbit 前端按以下顺序应用配置。后面的层可以覆盖前面的同一配置项。

1. `weasel.yaml` 的未打补丁原始内容。
2. `rabbit.yaml` 的默认覆盖项。
3. `weasel.custom.yaml` 中的用户补丁。
4. `rabbit.custom.yaml` 中的用户补丁。

前端使用独立 Rust `rime-config` 编译器解析相同的 YAML 引用和补丁。新版 Rabbit 默认文件以 `rabbit_defaults_format: overlay` 声明默认覆盖项；四层组装通过类型化编译计划完成，不生成中间 YAML。旧版显式引用和补丁仍兼容，追加列表等补丁操作只执行一次。

程序直接使用编译后的内存快照。存在有效 `rabbit.yaml` 源文件，且编译后的 `rabbit_config_version` 为 `"1"`、`config_version` 非空时，启用 Rabbit 覆盖配置。缺失 Rabbit 源文件时只使用 Weasel 配置，缓存文件无法单独启用扩展。编译失败保留最近有效的前端配置，输入引擎不受影响。

存在 Rabbit 源文件时只生成 `build/rabbit.yaml`，不存在时只生成 `build/weasel.yaml`。已有的另一份缓存不会被删除或覆盖。原版小狼毫通过正常部署生成自己的产物；两份源配置及用户补丁仍保持原有路径。编译结果也用于错误回退，不应手工修改。
删除 `rabbit.yaml` 不代表只关闭 Windows 11 外观，还会关闭依赖 Rabbit 配置的扩展。若仅不喜欢默认主题，建议在设置界面选择其他主题。

## 用户补丁的存放规则

设置界面和配置命令行共享相同的写入策略。

- 通用样式、通用输入状态配置、普通预设的字面颜色等写入 `weasel.custom.yaml`。
- Rabbit 专有配置、动态系统颜色、Rabbit 专有预设的选择和编辑写入 `rabbit.custom.yaml`。
- 将普通颜色改成系统颜色时，保留原有字面值，供不支持动态颜色的原版使用。
- 将同一配置改回普通值时，移除与之对应的 Rabbit 覆盖项。

旧版配置工具写入 `weasel.custom.yaml` 的部分扩展项会在部署时迁移。第一次迁移前保留原文件副本 `build/.rabbit/weasel.custom.before-migration.yaml`。当新版补丁已经明确设置同一值时，以新版补丁为准。

对于手写的复杂、嵌套或相互覆盖的补丁表达式，程序不会猜测删除范围。如果设置工具提示其与手写 Rabbit 补丁重叠，请直接编辑相应补丁。

## 实验渲染配置

实验渲染偏好属于 Rabbit 专有配置，正式发行包不会激活独立渲染路径。建议通过设置界面或 `weasel-config experimental` 命令设置；手工修改时写入 `rabbit.custom.yaml` 的 `patch`，执行 `weasel-config reload-frontend` 生效。

| 配置键（位于 `experimental/`） | 默认值 | 说明 |
| --- | --- | --- |
| `independent_rendering` | `false` | 启用独立 Renderer |
| `renderer_owned_presentation` | `false` | 完全独立候选窗呈现 |
| `disable_render_fallback` | `false` | 仅分离模式的 Legacy 回退开关 |
| `render_backend` | `d2d` | `d2d`、`vello` |
| `d2d_device_preference` | `cpu_first` | WARP 优先，亦可选择 `gpu_first` |
| `vello_gpu_backend` | `auto` | `auto`、`dx12`、`vulkan` |
| `renderer_priority` | `above_normal` | `normal`、`above_normal`、`high` |

详细操作、设备选择、诊断与回退约束见[实验渲染功能](experimental.md)。

## 全局样式

下面是通用配置的例子，保存为 `weasel.custom.yaml`。

```yaml
patch:
  "style/font_face": "Segoe UI Emoji, Microsoft YaHei"
  "style/font_point": 14
  "style/layout/type": horizontal
  "style/inline_preedit": true
  "style/label_format": "%s."
```

下例属于 Rabbit 扩展，保存为 `rabbit.custom.yaml`。

```yaml
patch:
  "style/layout/reserve_mark_space": true
  global_schema: true
  discard_preedit_on_external_termination: false
```

写入前端配置后，执行 `weasel-config reload-frontend`，无需重新部署输入方案。不要将两段示例直接拼成包含两个同名 `patch` 的 YAML 文件。

布局类型支持 `vertical`、`horizontal`、`vertical_text` 以及对应的 `+fullscreen` 形式。`vertical_text_with_wrap` 用于真正的文字竖排换列，不等同于普通竖直候选列表。

### 字体与候选窗尺寸

字号按配置的点数（pt）使用，程序根据窗口 DPI 换算实际像素。横向列表按字形自然字宽排版，不为每个字分配等宽字符格，也不会为了统一字符格而缩小 emoji。

字体映射可以包含较长的回退字体及 Unicode 区间列表，不再受旧版 2,047 字节的配置读取限制。emoji 分散在多个 Unicode 区间，部分还需要变体选择符或组合序列；实际彩色显示取决于字体覆盖和绘制端支持，不应仅使用单个连续区间判断。

普通竖直候选列表采用稳定行高和候选列宽下限。该下限来自实际字体中的代表性汉字、假名、韩文、全角字形和 emoji。长文本或超出基准的回退字形仍能扩展列宽。注释只有在可见时才参与布局。

显式设置行距 `style/layout/linespacing` 和基线 `style/layout/baseline` 时，保留对应的显式排版规则。真正的文字竖排、自动换行和最大宽度也有各自的约束。

`style/layout/reserve_mark_space` 控制候选高亮标记是否预留空间。启用后，高亮在候选项间移动时，可以减少因标记出现和消失带来的布局变化。

标签格式中的 `%s` 表示候选序号，`%%` 表示百分号。配置工具只允许至多一个 `%s`，不支持任意 printf 格式。完整样式键可执行 `weasel-config style list` 查询。

### 方案级与应用级设置

全局样式对多个方案生效，方案自身的 `style`、配色和图标等覆盖项可以改变实际候选窗。`app_options` 则负责为特定应用程序设置输入选项（例如默认英文模式）。不同窗口的实际状态可能因此不同，不应仅凭全局配置判断某个窗口的设置结果。

`global_ascii` 是共享中英文输入状态的通用选项，`global_schema` 是共享最近选择输入方案的 Rabbit 扩展。原始通用配置默认关闭全局中英文状态，Rabbit 默认开启全局输入方案。后者会保护其他会话中尚未结束的组合输入，待组合结束后再同步方案。

`discard_preedit_on_external_termination` 是 Rabbit 专属选项，默认关闭；开启后，宿主主动终止行内组合时尝试清除该组合的未确认文本。这不影响普通焦点切换、正常上屏及取消操作。如果宿主不允许修改原组合范围，则保留原文。

## 配色方案

使用 `style/color_scheme` 和 `style/color_scheme_dark` 分别选择浅色、深色候选窗预设。未指定深色预设时使用浅色预设。

配置中的 `preset_color_schemes` 包含每个预设的名称、颜色及颜色编码格式。如下 Rabbit 补丁定义一个预设，并将其应用于浅色模式。

```yaml
patch:
  "preset_color_schemes/fluent_light":
    name: Fluent Light
    color_format: rgba
    back_color: 0xf9f9f9ff
    text_color: 0x1a1a1aff
    border_color: 0xe0e0e0ff
    hilited_mark_color: system.accent
    hilited_candidate_back_color: 0xeaeaeaff
    hilited_candidate_text_color: 0x1a1a1aff
  "style/color_scheme": fluent_light
```

普通色值可使用十六进制或十进制。字面值的通道顺序取决于预设的 `color_format`，常见取值包括 `abgr`、`argb` 和 `rgba`。需要透明度时应确保相应的 alpha 值正确。编辑已有主题时，不应把另一种通道顺序的数值直接复制进去。

未配置的颜色字段会使用渲染器定义的回退规则。设置工具显示“继承”并不表示颜色一定透明，也不表示该颜色为零。

### 动态系统颜色

Rabbit 支持在配色中引用 Windows 系统调色板，而不是写死颜色值。

| 配置值 | 含义 |
| --- | --- |
| `system.accent` | 系统强调色 |
| `system.accent_light1`、`system.accent_light2`、`system.accent_light3` | 强调色浅阶 |
| `system.accent_dark1`、`system.accent_dark2`、`system.accent_dark3` | 强调色深阶 |
| `system.foreground` | 系统前景色 |
| `system.background` | 系统背景色 |

系统颜色标识区分大小写，不受预设字面颜色编码顺序影响。Windows 提供颜色及其 alpha。程序不会自动为任意背景推算可读的前景色，因此自定义配色应自行保证对比度。

首次添加引用或修改 YAML 后，需要部署。后续 Windows 报告颜色变化时，程序在运行时重新解析颜色并刷新活动主题，无需再次部署。

WinRT 调色板不可用时，强调色回退到 Win32 的高亮色，前景色、背景色回退到 Win32 的窗口文本色和窗口背景色。

## 部署和故障排查

- 仅修改前端配置后，运行 `weasel-config reload-frontend`；设置界面保存时自动刷新。一般配置会在现有组合结束后安全应用。修改输入方案或词典时仍使用托盘菜单的重新部署、设置页面的维护操作或 `weasel-config deploy`。
- 如果设置工具报告扩展不可用，请检查 `rabbit.yaml` 是否存在，并确认前端编译成功。
- 如果配置文件明明有新值，但程序仍使用旧值，请确认查看的是当前用户目录和有效前端配置，而不是共享目录中的原始文件。
- 不要直接编辑 `build/*.yaml`。这些文件会被再次部署覆盖。

原版小狼毫只读取自己的 Weasel 配置。将 Rabbit 专属配置留在 `rabbit.custom.yaml`，可以降低切回原版时配置无法应用的风险。项目保持对上游已有配置的单向向后兼容，不要求官方小狼毫支持 Rabbit 专有配置，也不将上游未修复的行为视作必须复现的正确行为。
