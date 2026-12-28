# 安装与更新

小狼毫提供安装版和便携版。两个发行形式使用相同的 Rime 引擎、Windows 文本服务（Text Services Framework，TSF）和配置工具。

## 系统要求

| 架构 | 最低目标系统 | 发行形式 |
| --- | --- | --- |
| x64 | Windows 10 1903（内部版本 18362） | 安装版、便携版 |
| ARM64 | Windows 11 24H2 | 安装版、便携版 |
| x86 | 仅开发和持续集成测试 | 不独立发布 |

x64 包包含 32 位和 64 位 TSF DLL，以便在不同架构的应用程序中输入。ARM64 包包含 x86、x64、ARM64 和 ARM64X 转发组件。由于没有 ARM32 TSF 组件，ARM64 包不支持更早的 Windows on ARM 系统。

最低目标系统不等于已经完成所有旧版本实机验证。Windows 10 的兼容性仍需实际运行验证。

## 选择预装方案

两个方案包共享相同的安装身份和小狼毫功能，区别在于预装输入数据。

| 方案包 | 预装内容 |
| --- | --- |
| Origin | 固定版本的 7 组 Rime 原始方案资源，包括明月拼音、注音、仓颉、地球拼音和五笔画 |
| Ice | 雾凇拼音及随包双拼方案，移除移动端 T9 方案和鼠须管配置，加入小狼毫智能直角引号处理器 |

两个包均保留 Rabbit 外观和扩展配置，默认每页 6 个候选字。用户的自定义配置和输入方案设置仍可覆盖默认值。

正式发行包不包含独立渲染进程或 Vello 实验功能。[Nightly](https://github.com/kaitoulapin/weasel/releases/tag/latest) 还提供带 `-independent-vello-gpu` 后缀的 x64 Origin 与 Ice 实验包，支持完全独立呈现。关于实验版，请参见[实验渲染功能](experimental.md)。

## 安装

1. 下载与系统原生架构匹配的安装程序。
2. 运行安装程序，按照提示选择安装位置、输入法注册地区、用户数据目录和应用显示语言。
3. 等待程序注册 Windows 文本服务并完成部署。安装完成后，可通过输入法托盘菜单或开始菜单打开设置界面。

首次安装时，用户数据目录默认为 `%APPDATA%\Rime`。显示语言默认跟随 Windows。安装程序默认开启自动检查更新，并提供添加到 PATH 的可选任务。升级时保留已经保存的选择。

输入法注册地区依据 Windows 首选语言等设置选择。注册地区决定 Windows 如何列出输入法，不决定 Rime 使用哪种输入方案。

| 地区参数 | 地区 |
| --- | --- |
| `hans` | 中国大陆 |
| `hant` | 中国台湾 |
| `hongkong` | 中国香港 |
| `macau` | 中国澳门 |
| `singapore` | 新加坡 |

如果 Windows 已经将同一文字系统下的中文地区合并到其他首选语言，安装程序不会悄悄改为另一个地区。请先在 Windows 设置中调整首选语言，再安装或启用所需注册配置。

## 静默安装

安装程序支持 Inno Setup 的静默参数。例如，在 PowerShell 中执行以下命令（将文件名换成实际下载的文件名）。

```powershell
.\weasel-x64-<version>-origin-installer.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-
```

以下参数可覆盖安装选项。

| 参数 | 含义 |
| --- | --- |
| `/LANG=zhcn` | 安装器语言。另支持 `en`、`zhtw`、`ja`、`ko` |
| `/PROFILE=hans` | 输入法注册地区，取值见上表 |
| `/USERDIR="D:\Rime data"` | 使用指定用户数据目录。`/USERDIR=default` 恢复默认目录 |
| `/DISPLAYLANGUAGE=zh-Hans` | 应用显示语言，可选 `system`、`en-US`、`zh-Hans`、`zh-Hant`、`ja-JP`、`ko-KR` |
| `/MERGETASKS=addpath` | 启用添加到 PATH 的任务 |
| `/MERGETASKS=!addpath` | 禁用添加到 PATH 的任务 |

添加到 PATH 仅适用于标准 Program Files 安装目录。安装器只移除自己先前添加的路径，不修改其他程序的 PATH 项。更改后应重新打开终端。

切换用户数据目录不会迁移文件。修改目录前应自行备份或迁移所需内容。

## 升级与切换方案包

可以在同一安装目录覆盖升级，也可以在 Origin 和 Ice 之间切换。安装程序先停止旧服务，安装新文件，然后通过配置工具清理已不再随包分发的旧资源、注册 TSF 并部署。

程序使用资源清单及 SHA-256 摘要识别由发行包管理的文件。它只清理能够确认属于旧包、且新包不再提供的原始文件，包括历史版本的 T9 资源。手动新增或修改的文件及用户数据应保留。

不要手动删除 `metadata/.rabbit-bundle-installed.manifest` 或编辑 `metadata/rabbit-bundle.manifest`。如果用户目录与受管理资源目录重叠，清理程序会拒绝危险操作，而不是删除用户文件。完整的清理规则见[构建与发布](../development/build.md#预装资源管理)。

升级后如果应用仍加载旧 TSF DLL，关闭相关应用或注销 Windows 后重新登录。设置应用的版本号不能证明其他进程已经重新加载 DLL。

## 卸载

在 Windows 应用设置中卸载小狼毫，或运行原安装程序提供的卸载器。卸载器注销文本服务并移除相应程序和已确认的包资源。

用户数据目录不会作为预装资源清理。用户自行添加或修改的共享资源可能仍留在安装目录。部分旧版本的安装记录具有原先的卸载规则，迁移前仍建议备份重要配置。

如果改用便携版，请先卸载安装版，避免两个目录争用相同的注册身份。

## 后续阅读

- [便携版](README-PORTABLE.md)
- [设置界面](settings.md)
- [配置文件与外观](configuration.md)
