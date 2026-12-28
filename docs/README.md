# 小狼毫文档

小狼毫（Rabbit IME）是上游小狼毫（Weasel）的 Rust 移植版，由个人维护。它使用 Rime 输入法引擎，在 Windows 上提供文本服务、候选窗、配置命令行和图形设置界面。

本项目包含上游尚未收录的修复和扩展，并保持对上游的单向向后兼容：本项目兼容上游已有的输入协议、配置格式和用户数据，上游不保证支持 Rabbit 专有的扩展与行为。本项目不是 Rime 官方发行版本。

本文档介绍当前实现，而不是历史迁移方案。文档中的“小狼毫”指本项目；必要时以“官方小狼毫”区分上游。界面和文件中的 Weasel、Rabbit 名称分别对应原有系统注册身份和本项目的扩展功能。

## 用户指南

| 文档 | 内容 |
| --- | --- |
| [安装与更新](user/install.md) | 系统要求、发行包、安装、升级和卸载 |
| [便携版](user/README-PORTABLE.md) | 解压、注册、移动目录和注销 |
| [设置界面](user/settings.md) | 输入方案、外观、输入行为、词典和维护 |
| [配置文件与外观](user/configuration.md) | 配置覆盖顺序、样式、配色、系统颜色和兼容性 |
| [配置命令行](user/cli.md) | `weasel-config` 的命令、参数和使用限制 |
| [实验渲染功能](user/experimental.md) | 分离绘制、完全独立呈现、Vello、图形设备和实际状态 |

## 开发者文档

| 文档 | 内容 |
| --- | --- |
| [项目架构](development/architecture.md) | 进程边界、crate 职责和原生代码 |
| [构建与发布](development/build.md) | Xmake、Cargo、依赖、安装包和持续集成 |
| [输入引擎与通信](development/engine-and-ipc.md) | 会话、Server、传统 IPC 和线程所有权 |
| [配置与维护](development/configuration.md) | 配置库、部署事务、热重载和设置界面实现 |
| [候选窗与布局](development/rendering.md) | 布局、绘制、呈现、命中测试和预览 |
| [独立渲染](development/independent-rendering.md) | 两类独立模式、渲染协议、零回读呈现、资源管理和兼容路径 |
| [安全与资源所有权](development/safety.md) | Rust 安全边界、RAII、FFI 和进程认证 |
| [测试与诊断](development/testing.md) | 测试目标、A/B 对照、性能测量和故障排查 |

## 文档维护原则

- 以仓库中的当前代码、构建脚本和命令帮助为准。配置项应注明默认值、生效条件和失败行为。
- 用户指南说明操作和实际效果，开发者文档说明接口、职责及实现约束。实验功能与正式发行功能应明确区分。
- 性能数据必须注明测试环境、测量边界和样本条件。已经结束的实验过程保留在 Git 历史中，不作为当前功能说明。
- 使用简体中文正文，统一术语和标题层级。保留必要的英文标识符、命令、文件路径和原始配置键。

写作排版参考[《中文技术文档的写作规范》](https://github.com/ruanyf/document-style-guide)。
