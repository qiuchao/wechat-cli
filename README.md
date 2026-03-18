# WeChat TUI

终端版微信客户端，基于 [openwechat](https://github.com/eatmoreapple/openwechat) 协议库，提供命令行交互体验。

## 项目定位

一个运行在终端中的微信客户端。界面参考微信桌面版：左侧会话/联系人列表，右侧聊天记录，完全键盘操作。采用前后端分离架构，Daemon 后台常驻保持微信在线，TUI 客户端可随时连接/断开，不影响账号登录状态。

## 技术栈

| 组件 | 技术 | 说明 |
|------|------|------|
| Daemon | Go + openwechat | 后端服务，微信协议、消息处理、数据存储 |
| TUI | Rust + Ratatui | 终端界面，键盘交互 |
| 存储 | SQLite (WAL + FTS5) | 本地消息存储，全文搜索 |
| 通信 | TCP + JSON-RPC 2.0 | TUI 与 Daemon 之间的通信协议 |

## 平台支持

- macOS
- Linux

## 快速开始

### 前置要求

- Go 1.21+
- Rust 1.75+
- GCC（CGO 编译 SQLite FTS5 需要）

### 构建

```bash
git clone https://github.com/qiuchao/wechat-cli.git
cd wechat-cli
make build
```

### 测试模式（无需微信登录，推荐开发时使用）

```bash
# 终端 1：启动 Daemon（测试模式，自动模拟登录和消息）
./bin/wechat-daemon --config config.test.toml

# 终端 2：启动 TUI
./bin/wechat-tui
```

### 生产模式（真实微信登录）

```bash
# 终端 1：启动 Daemon（自动加载 config.prod.toml）
./bin/wechat-daemon

# 终端 2：启动 TUI
./bin/wechat-tui
```

首次启动后扫描二维码登录，之后通过热登录自动恢复会话，无需重复扫码。

### 发布部署

```bash
# 编译并部署到 ~/Applications/wechat-cli/
make deploy-prod

# 启动 Daemon（后台运行）
cd ~/Applications/wechat-cli
nohup ./wechat-daemon > wechat-daemon.log 2>&1 &
```

## 文档

- [技术架构](docs/ARCHITECTURE.md) - 系统架构、模块设计、通信协议、数据库结构
- [功能清单](docs/FEATURES.md) - 完整功能列表
- [开发指南](docs/DEVELOPMENT.md) - 构建、测试模式、调试方法

## 注意事项

- 本项目仅供学习和个人使用
- 请遵守微信使用条款和相关法律法规
- 使用 Web 登录模式（`desktop_mode = false`），不要使用桌面模式
- 频繁扫码登录有封号风险，开发阶段请使用测试模式

## 致谢

- [openwechat](https://github.com/eatmoreapple/openwechat) - 微信协议库
- [Ratatui](https://github.com/ratatui-org/ratatui) - Rust TUI 框架
- [SQLite](https://www.sqlite.org/) - 嵌入式数据库
