# 配置命令行

`weasel-config.exe` 用于配置、部署和维护小狼毫。命令及错误输出使用英语。它与设置界面共享配置库和校验规则，不需要创建预览窗或启动设置程序。

以下示例假定当前目录为安装目录，或已经将程序加入 PATH。PowerShell 未将当前目录加入命令搜索路径时，请使用 `.\weasel-config.exe`。

```powershell
weasel-config --help
weasel-config --version
weasel-config theme --help
```

查询命令通常不会暂停输入。写入命令在必要时执行维护事务，待部署或词典操作结束后再恢复输入服务。退出码为 0 表示命令成功，普通执行错误返回 1。系统注册等操作可能返回其自身的退出码。

## 部署与同步

```text
weasel-config deploy
weasel-config reload-frontend
weasel-config sync
```

`deploy` 重新部署 Rime 工作区和前端配置。`reload-frontend` 只重新编译并刷新前端配置，不进入 Rime 维护模式；活动组合结束后应用新的完整快照。`sync` 同步用户数据，并等待工作完成。两者使用当前注册用户目录，默认读取 `%APPDATA%\Rime`。

## 输入方案

| 命令 | 作用 |
| --- | --- |
| `schema list` | 列出已安装的方案 |
| `schema selected` | 列出已启用的方案 |
| `schema show <id>` | 查询方案名称、启用状态、作者和简介 |
| `schema hotkeys` | 查询切换器快捷键 |
| `schema set <id> [id...]` | 按指定顺序替换启用列表并部署 |

例如，仅启用已安装的雾凇拼音方案：

```powershell
weasel-config schema set rime_ice
```

`schema set` 不会立即替你切换当前输入会话中的方案，也不会安装缺失的方案。

## 主题与样式

### 主题

| 命令 | 作用 |
| --- | --- |
| `theme list` | 列出可用配色方案 |
| `theme show` | 查询当前浅色、深色预设 |
| `theme set light <id>` | 设置浅色预设并部署 |
| `theme set dark <id>` | 设置深色预设并部署 |
| `theme color list <id>` | 查询颜色格式和所有颜色字段 |
| `theme color get <id> <key>` | 查询特定颜色字段 |
| `theme color set <id> <key> <value>` | 修改特定颜色字段并部署 |

例如，使用现有 `win11_light` 预设：

```powershell
weasel-config theme set light win11_light
weasel-config theme color get win11_light hilited_mark_color
weasel-config theme color set win11_light hilited_mark_color system.accent_dark1
```

设置颜色不会修改全局样式或其他预设。写入动态系统颜色要求 Rabbit 配置有效。设置字面颜色时应保持预设的原有通道顺序，详见[配置文件与外观](configuration.md#配色方案)。

### 全局样式

```powershell
weasel-config style list
weasel-config style get style/font_point
weasel-config style set style/font_point 16
weasel-config style set style/layout/type horizontal
weasel-config style set style/font_face "Microsoft YaHei"
```

`style get <key>` 和 `style set <key> <value>` 使用完整的 YAML 键。允许的字段由共享样式目录定义，配置库会校验数值、文本和枚举值。`style list` 是当前构建支持字段的完整列表。

未指定的字段显示为 `(inherited)`，表示实际值由有效配置或渲染器的回退规则决定。

主题列表和方案列表在终端中对齐显示。重定向输出时使用制表符分隔（TSV）；需要处理多行内容的详情与样式输出会对制表符、换行和反斜杠转义。

## 用户词典

| 命令 | 作用 |
| --- | --- |
| `dict list` | 列出用户词典名称 |
| `dict backup <name>` | 生成 Rime 用户词典快照并输出路径 |
| `dict restore <file>` | 恢复或合并词典快照 |
| `dict export <name> <file>` | 导出词典文本 |
| `dict import <name> <file>` | 导入词典文本 |

例如：

```powershell
weasel-config dict list
weasel-config dict export rime_ice "D:\backup\rime_ice.txt"
```

`dict list` 只读取目录，不打开数据库或暂停输入。其他词典命令需要访问相应用户数据库，因此使用维护事务。Rime 快照和导出的文本是不同格式。

## 目录与用户偏好

### 目录

```text
weasel-config folder path <user|program|log>
weasel-config folder open <user|program|log>
weasel-config user-dir get
weasel-config user-dir set <absolute-path>
weasel-config user-dir reset
```

`folder path` 只输出解析后的路径。`folder open` 在文件资源管理器中打开目录，用户目录或日志目录不存在时会尝试创建。它们不进入维护模式。

`user-dir set` 只保存绝对路径，不自动移动或创建数据文件。`reset` 恢复 `%APPDATA%\Rime`。更改目录后需要重新启动算法服务，再部署或输入。

### 显示语言

```text
weasel-config language get
weasel-config language effective
weasel-config language set <system|en-US|zh-Hans|zh-Hant|ja-JP|ko-KR>
weasel-config language reset
```

`get` 查询保存的偏好，`effective` 查询实际解析的语言。通过命令行修改后，重新打开相关应用以应用其语言设置。设置界面自身的语言选择支持即时刷新。

### 更新

```text
weasel-config update status
weasel-config update enable
weasel-config update disable
weasel-config update channel get
weasel-config update channel set <release|testing>
```

`status` 返回 `enabled` 或 `disabled`。开启或关闭自动检查更新后，重新启动 WeaselServer 使 WinSparkle 读取偏好。更新命令不会立即下载或安装更新。

更新频道控制普通包下一次手动检查更新所使用的 Rabbit GitHub Release 信息源，与自动检查开关独立。默认频道为 `release`（正式版），`testing` 为 Nightly。普通包正常启动服务时初始化正式版信息源；手动检查会在同一个 WinSparkle 实例中切换到所选频道，后续自动检查可能沿用该信息源，直到再次切换或重启服务。实验包只检查 Nightly，避免被替换为普通包。更新保持架构和 Origin/Ice 发行类型，便携包只提供浏览器下载链接，不会运行安装程序。未发布的诊断/开发包不自动检查更新，手动检查则打开 GitHub Release 页面。

### Windows 键盘开关事件

```text
weasel-config input-toggle get
weasel-config input-toggle set <ascii|ime>
```

默认方式为 `ascii`，即保持 TSF 键盘开启，通过 Rime 切换中英文状态。选择 `ime` 后，Windows 键盘开关事件直接打开或关闭 TSF 键盘；关闭时，键盘事件交给应用程序处理。

这是对 Windows 键盘开关事件（通常为 Ctrl+Space）的兼容选项，不是 Rime 输入方案的切换快捷键。修改后重新聚焦应用程序即可生效，无需部署。

## 实验功能

普通发行包没有 `experimental` 子命令。支持独立渲染的构建包含以下命令，每项偏好均可查询和设置。

| 命令 | 设置参数 |
| --- | --- |
| `experimental independent-rendering get/set` | `true` 或 `false` |
| `experimental renderer-owned-presentation get/set` | `true` 或 `false` |
| `experimental disable-render-fallback get/set` | `true` 或 `false` |
| `experimental render-backend get/set` | `d2d` 或 `vello` |
| `experimental d2d-device-preference get/set` | `cpu-first`（默认）或 `gpu-first` |
| `experimental vello-gpu-backend get/set` | `auto`、`dx12` 或 `vulkan` |
| `experimental renderer-priority get/set` | `normal`、`above-normal` 或 `high` |
| `experimental status` | 无参数，查询实际呈现状态 |

上表中的 `get/set` 代表两个独立子命令。设置示例和生效条件见[实验渲染功能](experimental.md)。

## 系统注册和输入法配置

系统注册命令在需要时请求管理员权限。

```text
weasel-config setup install --language <region>
weasel-config setup uninstall
weasel-config setup portable-install [--language <region>]
weasel-config setup portable-uninstall
```

`<region>` 可选 `hans`、`hant`、`hongkong`、`macau` 或 `singapore`。普通安装版应使用安装器和卸载器完成程序文件的安装与删除，便携版应使用随包脚本。`setup` 命令主要供这些安装流程调用，不等同于完整的应用安装器。

### 当前用户的 Windows 输入法配置

```text
weasel-config profile list
weasel-config profile enable [--language <region>]
weasel-config profile disable [--remove-language]
weasel-config profile migrate [--dry-run]
```

`profile` 操作只管理 Windows 文本服务输入法配置，不修改 Rime 方案。

- `list` 查询首选语言标签、输入法顺序和显式的默认输入法。
- `enable` 启用已经注册的 TSF 组件。显式指定地区时，必要情况下可以添加对应首选语言。
- `disable` 移除当前用户的小狼毫 TSF 配置。如果它是某语言最后一个输入法，必须显式提供 `--remove-language`；程序不会移除所有语言。
- `migrate` 将已启用的旧 IMM 输入法配置替换为 TSF，并尽量保留原顺序。`--dry-run` 只显示迁移计划。

Windows 可能将同一文字系统下的不同中文地区合并到已存在的首选语言。若选定标签缺失且冲突语言存在，命令会拒绝修改，需要先调整 Windows 首选语言。

`profile install --language <region>` 和 `profile uninstall --language <region>` 是安装流程专用操作。其余隐藏的安装辅助命令也不属于日常用户配置接口。

## 手动维护事务

```text
weasel-config maintenance enter
weasel-config maintenance leave
weasel-config maintenance run -- <program> [arguments...]
```

执行 `enter` 后应保持该终端运行，服务通过维护互斥量保持暂停状态。按 Ctrl+C 结束，或在另一终端执行 `leave` 请求恢复输入服务。

`run` 用于在维护期间运行外部程序。即使子程序失败，包装器也会尝试恢复输入服务，正常情况下返回子程序退出码。外部程序不要再次启动小狼毫部署器，否则会争用已有维护锁。

强制结束维护包装器可能来不及执行恢复操作。发生这种情况时，运行 `maintenance leave`。维护请求的应答仅表示服务收到相应请求，不是独立的服务状态查询接口。

### 输入行为

查询或调整宿主主动终止行内组合时的策略（默认保留）：

```powershell
weasel-config behavior get
weasel-config behavior discard-external-preedit on
weasel-config behavior discard-external-preedit off
```
