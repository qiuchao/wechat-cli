# WeChat TUI

终端版微信客户端，基于 [openwechat](https://github.com/eatmoreapple/openwechat) 协议库，提供类似 Claude Code / Cursor CLI 风格的命令行交互体验。

## 项目定位

一个运行在终端中的全功能微信客户端。界面参考微信桌面版：左侧联系人/会话列表，右侧聊天记录，完全键盘操作。采用前后端分离架构，Daemon 后台常驻保持微信在线，TUI 客户端可随时连接/断开，不影响账号登录状态。

## 技术栈

| 组件 | 技术 | 说明 |
|------|------|------|
| Daemon | Go + openwechat | 后端服务，微信协议、消息处理、数据存储 |
| TUI | Rust + Ratatui | 终端界面，键盘交互 |
| 存储 | SQLite (FTS5) | 本地消息存储，全文搜索 |
| 通信 | TCP + JSON-RPC 2.0 | TUI 与 Daemon 之间的通信协议 |

## 平台支持

- Linux（主要目标平台）
- macOS
- (Web 界面后续扩展，前期不实现)

## 快速开始

### 前置要求

- Go 1.21+
- Rust 1.75+
- GCC (CGO 编译 SQLite FTS5 需要)

### 构建

```bash
git clone https://github.com/qiuchao/wechat-cli.git
cd wechat-cli
make build
```

### 运行

```bash
# 终端 1: 启动 Daemon
./bin/wechat-daemon

# 终端 2: 启动 TUI
./bin/wechat-tui
```

### 测试模式（无需微信登录）

```bash
# 使用测试配置启动 Daemon，模拟微信功能，零封号风险
cd daemon
CGO_ENABLED=1 go run -tags "fts5" main.go --config ../config.test.toml
```

## 文档

- [需求文档](docs/REQUIREMENTS.md) - 项目需求与功能范围
- [技术架构](docs/ARCHITECTURE.md) - 系统架构与设计方案
- [功能清单](docs/FEATURES.md) - 完整功能列表与开发计划
- [开发指南](docs/DEVELOPMENT.md) - 开发环境、测试模式、调试方法

## 注意事项

- 本项目仅供学习和个人使用
- 请遵守微信使用条款和相关法律法规
- 频繁登录有封号风险，开发阶段请使用测试模式
- 账号安全风险自负

## 致谢

- [openwechat](https://github.com/eatmoreapple/openwechat) - 微信协议库
- [Ratatui](https://github.com/ratatui-org/ratatui) - Rust TUI 框架
- [SQLite](https://www.sqlite.org/) - 嵌入式数据库
