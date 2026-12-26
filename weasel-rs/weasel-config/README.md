# 小狼毫配置库

`config-api` 特性提供安全、类型化的阻塞配置接口 `Config`。设置界面和命令行使用同一套配置 API，不需要执行 CLI 或解析控制台输出。请在 UI 线程之外执行阻塞操作。

库负责解析当前用户配置目录、获取必要的锁、调用安全的 `rime-api-xbuild`、完成配置部署或词典操作，并通知服务恢复。Rabbit 渲染偏好使用独立的前端编译和重载事务。

Xmake 为 Cargo 提供匹配的 librime SDK，样式解析和候选相关的值类型由 `weasel-core` 维护。

- [配置命令行](../../docs/user/cli.md)
- [配置与维护实现](../../docs/development/configuration.md)
- [构建和发布](../../docs/development/build.md)
