# 小狼毫输入法

[![发行版本](https://img.shields.io/github/v/release/kaitoulapin/weasel)](https://github.com/kaitoulapin/weasel/releases)
[![构建状态](https://github.com/kaitoulapin/weasel/actions/workflows/ci.yml/badge.svg?branch=rabbit-ime)](https://github.com/kaitoulapin/weasel/actions/workflows/ci.yml)

小狼毫（Rabbit IME）是上游小狼毫（Weasel）的 Rust 移植版，由个人维护。它使用 Rime 输入法引擎，在 Windows 上提供文本服务、候选窗、配置命令行和图形设置界面。

本项目包含上游尚未收录的修复及扩展，并在本项目所支持的平台范围内保持对上游的单向向后兼容：兼容官方小狼毫已有的输入协议、配置格式及用户数据，但不保证支持上游的全部目标平台。官方小狼毫不保证识别本项目新增的 Rabbit 扩展及行为。兼容性不意味着与上游的行为完全一致，部分差异属于本项目有意设计的变更。

本项目并非 Rime 官方发行版本。反馈问题时，请区分问题来源：本项目特有的问题应向本项目反馈，能够在官方小狼毫中复现的上游问题应向相应的上游项目反馈。若暂时无法判断问题归属，建议先提供复现步骤、版本信息及必要的对照测试结果，以便定位原因。

应用服务、配置工具、设置界面、IPC 传输和候选窗渲染已使用 Rust 实现。Windows TSF 前端仍使用 C++23 命名模块，保留 COM、文本编辑、原生适配和少量兼容协议解析。

## 安装

从[发行页面](https://github.com/kaitoulapin/weasel/releases)选择与系统架构匹配的安装版或便携版。

- x64：目标为 Windows 10 1903 或更高版本，旧版 Windows 的实际兼容性仍需实机验证。
- ARM64：需要 Windows 11 24H2 或更高版本。
- x86：仅构建和持续集成测试，不独立发布。

Origin 内置原始 Rime 方案，Ice 内置雾凇拼音。两个包共享 Rabbit 外观和扩展，默认每页 6 个候选字。正式发行包不包含实验渲染功能。Nightly 另提供 x64 实验版（文件名包含 `-independent-vello-gpu`），供测试分离绘制、完全独立呈现及 Vello GPU 后端。

安装程序提供注册地区、用户数据目录和应用显示语言等选项。使用便携版仍需要注册 Windows 文本服务。

## 使用与配置

从 Windows 输入法列表选择小狼毫开始输入。方案切换快捷键取决于当前 Rime 配置，可以在设置界面的输入方案页面查看。

通过托盘菜单、TSF 语言栏或开始菜单打开设置。用户数据目录默认为 `%APPDATA%\Rime`；便携版默认使用相邻的 `userdata\` 目录。编辑配置文件后需要重新部署。也可以通过随包提供的 `rime-install.exe`（plum-rs）安装更多 Rime 方案。

## 文档

完整的简体中文文档请见[文档索引](docs/README.md)。

- [安装与更新](docs/user/install.md)
- [便携版](docs/user/README-PORTABLE.md)
- [设置界面](docs/user/settings.md)
- [配置文件与外观](docs/user/configuration.md)
- [配置命令行](docs/user/cli.md)
- [实验渲染功能](docs/user/experimental.md)
- [项目架构](docs/development/architecture.md)
- [构建与发布](docs/development/build.md)

Rime 的通用定制方法可参考[《Rime 定制指南》](https://github.com/rime/home/wiki/CustomizationGuide)。官方小狼毫及其原有配置项目见[上游仓库](https://github.com/rime/weasel)。

## 致谢

本项目基于中州韵输入法引擎（Rime Input Method Engine）及官方小狼毫等开源项目。

式恕堂，版權所無。

### 输入方案设计

- [雾凇拼音（Rime Ice）](https://github.com/iDvel/rime-ice)：iDvel 及社区贡献者，Ice 包固定对应 2026.06.30 发行归档（GPL-3.0-only）。
- 朙月拼音（明月拼音）系列及八股文词典：部分数据来自 CC-CEDICT、Android 拼音、新酷音、OpenCC 等开源项目。维护者：佛振、瑾昀。
- 注音、地球拼音：维护者为佛振、瑾昀。
- 仓颉五代：发明人为朱邦复先生，码表源自 [www.chinesecj.com](https://www.chinesecj.com/)，构词码表作者为惜缘。

五笔、粤拼、上海及苏州吴语、中古汉语拼音和国际音标等方案可以通过 [plum-rs](https://github.com/rime-rs/plum-rs) 获取。

### 上游程序设计

- [佛振](https://github.com/lotem)
- [邹旭](https://github.com/zouxu09)
- [Xiangyan Sun](https://github.com/wishstudio)
- [Prcuvu](https://github.com/Prcuvu)
- [nameoverflow](https://github.com/nameoverflow)
- [fxliang](https://github.com/fxliang)
- [Azuk 443](https://github.com/determ1ne)

查看更多[上游代码贡献者](https://github.com/rime/weasel/graphs/contributors)。

### 美术

- 图标设计：Patricivs。
- 配色方案：Aben、P1461、Patricivs、skoj、佛振、五磅兔。
- 雾凇拼音和万象拼音等项目的配置设计亦为 Rabbit 外观提供了参考。

### 开源依赖

感谢 [librime](https://github.com/rime/librime)、[OpenCC](https://github.com/BYVoid/OpenCC)、[LevelDB](https://github.com/google/leveldb)、[marisa-trie](https://github.com/s-yata/marisa-trie)、[yaml-cpp](https://github.com/jbeder/yaml-cpp)、[GoogleTest](https://github.com/google/googletest)、[Boost](https://www.boost.org/)（兼容性测试）、[WIL](https://github.com/microsoft/wil)、[WinSparkle](https://github.com/vslavik/winsparkle)、[plum-rs](https://github.com/rime-rs/plum-rs)、[GPUI](https://github.com/zed-industries/gpui)、[tray-icon](https://github.com/tauri-apps/tray-icon)、[muda](https://github.com/tauri-apps/muda)、[Vello](https://github.com/linebender/vello)、[wgpu](https://github.com/gfx-rs/wgpu) 及其他开源项目。具体构建依赖和版本由本仓库的 Xmake 包定义、Cargo 清单与锁文件维护。

## 许可证

本项目沿用小狼毫的 GPLv3 许可。详见 [LICENSE.txt](LICENSE.txt)。第三方软件各自适用相应的许可证。

Rime 项目主页：[rime.im](https://rime.im)。
