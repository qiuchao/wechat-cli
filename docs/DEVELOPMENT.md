# 开发指南

## 1. 环境准备

### 1.1 必需依赖

| 工具 | 最低版本 | 用途 |
|------|---------|------|
| Go | 1.21+ | Daemon 后端 |
| Rust | 1.75+ | TUI 客户端 |
| GCC | - | CGO 编译（SQLite FTS5） |

### 1.2 可选依赖

| 工具 | 用途 | 安装 |
|------|------|------|
| ffmpeg/ffprobe | 视频封面提取、语音格式转换 | `apt install ffmpeg` / `brew install ffmpeg` |
| 音频播放器 (Linux) | 语音播放 | ffplay(推荐) / mpv / mplayer / vlc |

macOS 和 Linux 使用系统内置命令打开媒体文件（`open` / `xdg-open`）。

### 1.3 GCC 安装

**Linux (Ubuntu/Debian)**:
```bash
sudo apt-get install gcc build-essential
```

**macOS**:
```bash
xcode-select --install
```

---

## 2. 构建

### 2.1 一键构建

```bash
make build
```

### 2.2 分别构建

```bash
# Daemon（启用 FTS5 全文搜索）
cd daemon
CGO_ENABLED=1 go build -tags "fts5" -o ../bin/wechat-daemon .

# TUI
cd tui
cargo build --release
cp target/release/wechat-tui ../bin/
```

### 2.3 开发模式运行

```bash
# Daemon（自动重新编译）
cd daemon
CGO_ENABLED=1 go run -tags "fts5" main.go

# TUI
cd tui
cargo run
```

---

## 3. 测试模式

### 3.1 为什么需要测试模式

- 频繁登录微信会触发风控，可能被封号
- 开发阶段不需要真实微信连接
- 测试模式提供完整的模拟环境，零风险

### 3.2 启动测试模式

```bash
# 使用测试配置启动 Daemon
cd daemon
CGO_ENABLED=1 go run -tags "fts5" main.go --config ../config.test.toml
```

或通过环境变量：
```bash
export WECHAT_TEST_MODE=true
go run -tags "fts5" main.go
```

### 3.3 测试模式特性

| 特性 | 测试模式 | 生产模式 |
|------|---------|---------|
| 登录方式 | 模拟二维码，ESC 自动登录 | 真实扫码 |
| 联系人 | 预定义数据 (testdata.json) | 真实微信 |
| 消息接收 | 定时模拟消息 | 真实消息 |
| 消息发送 | 记录日志 | 发送到微信 |
| 数据目录 | `data/test/` | `~/.wechat-cli/` |
| 网络依赖 | 不需要 | 需要 |
| 封号风险 | 零 | 频繁登录有风险 |

### 3.4 测试配置

`config.test.toml`:
```toml
[daemon]
data_dir = "data/test"
log_level = "debug"

[api]
host = "127.0.0.1"
port = 8081

[testing]
enabled = true
mock_qrcode = "TEST_MODE_QRCODE"
auto_login = true
data_file = "daemon/testing/testdata.json"
simulate_delay = true
message_interval = 10
```

| 配置项 | 说明 | 默认值 |
|--------|------|--------|
| `enabled` | 启用测试模式 | `false` |
| `mock_qrcode` | 二维码标识 | `TEST_MODE` |
| `auto_login` | ESC 后自动登录 | `true` |
| `data_file` | 测试数据文件路径 | `daemon/testing/testdata.json` |
| `simulate_delay` | 模拟网络延迟 | `true` |
| `message_interval` | 模拟消息间隔(秒) | `30` |

### 3.5 自定义测试数据

编辑 `daemon/testing/testdata.json`：

```json
{
  "users": [
    {
      "id": "test_user_001",
      "name": "张三",
      "nickname": "张三",
      "avatar": ""
    }
  ],
  "groups": [
    {
      "id": "test_group_001",
      "name": "项目讨论组",
      "members": ["test_user_001", "mock_self"]
    }
  ],
  "messages": [
    {
      "from": "test_user_001",
      "to": "mock_self",
      "type": 1,
      "content": "你好！这是测试消息",
      "timestamp": ""
    }
  ]
}
```

### 3.6 测试模式架构

```
AccountManager.Login()
        │
        ├── cfg.Testing.Enabled == true
        │       └── TestLoginManager → MockBot
        │
        └── cfg.Testing.Enabled == false
                └── LoginManager → RealBotAdapter (openwechat)
```

测试模块完全非侵入式，所有测试代码在 `daemon/testing/` 目录，通过接口抽象（`BotInterface`）与生产代码解耦。

### 3.7 测试日志

测试模式日志带 `[TEST]` 前缀：
```
[TEST] Creating TestLoginManager for test mode
[TEST] Test data loaded users=3 groups=2 messages=4
[TEST] MockBot login started
[TEST] Login successful
[TEST] Using MockBot for message handling
```

---

## 4. 项目结构

```
wechat-cli/
├── daemon/             # Go 后端服务
│   ├── account/        # 账号管理（登录/登出/状态）
│   ├── api/            # TCP API 服务器 (JSON-RPC 2.0)
│   ├── config/         # 配置管理
│   ├── contact/        # 联系人管理
│   ├── group/          # 群组管理
│   ├── logger/         # 日志
│   ├── media/          # 媒体处理（下载/转换）
│   ├── message/        # 消息处理（接收/发送/搜索/导出）
│   ├── notification/   # 桌面通知
│   ├── storage/        # 数据库（SQLite + FTS5）
│   ├── testing/        # 测试模块（MockBot）
│   ├── web/            # Web API（后续扩展）
│   └── main.go         # 入口
├── tui/                # Rust TUI 客户端
│   └── src/
│       ├── ui/         # UI 组件
│       ├── app.rs      # 应用状态
│       ├── connection.rs # Daemon 通信
│       ├── event.rs    # 事件循环
│       └── main.rs     # 入口
├── web/                # Web 前端（后续扩展）
├── scripts/            # 构建/部署脚本
├── config.example.toml # 配置模板
├── config.test.toml    # 测试配置
└── Makefile            # 构建配置
```

---

## 5. 开发流程

### 5.1 日常开发

1. 始终使用测试模式开发
2. 终端 1 启动 Daemon（测试模式）
3. 终端 2 启动 TUI
4. 修改代码后重启对应组件

### 5.2 真实微信测试

仅在以下情况使用真实微信登录：
- 新功能开发完毕，需验证与真实微信的兼容性
- 发布前的最终验证

```bash
# 生产模式启动
cd daemon
CGO_ENABLED=1 go run -tags "fts5" main.go --config ../config.toml
```

### 5.3 数据库检查

```bash
# 查看账号列表
sqlite3 ~/.wechat-cli/main.db "SELECT * FROM accounts;"

# 查看消息数量
sqlite3 ~/.wechat-cli/accounts/{id}.db "SELECT COUNT(*) FROM messages;"

# 全文搜索测试
sqlite3 ~/.wechat-cli/accounts/{id}.db \
  "SELECT * FROM messages WHERE id IN (SELECT rowid FROM messages_fts WHERE messages_fts MATCH '关键词');"
```

### 5.4 代码格式化

```bash
# Go
make fmt-daemon    # 或 cd daemon && go fmt ./...

# Rust
make fmt-tui       # 或 cd tui && cargo fmt
```

---

## 6. 数据位置

```
~/.wechat-cli/              # 生产数据
├── main.db                 # 主数据库
├── accounts/{id}.db        # 账号数据库
└── media/{id}/             # 媒体文件
    ├── images/
    ├── voices/
    ├── videos/
    └── files/

data/test/                  # 测试数据（仅测试模式）
├── main.db
└── accounts/{id}.db
```

---

## 7. 常见问题

### 编译时提示 "gcc: command not found"

安装 GCC，FTS5 需要 CGO 编译。参见 1.3 节。

### SQLite "no such module: fts5"

确保使用 `-tags "fts5"` 编译选项：
```bash
CGO_ENABLED=1 go build -tags "fts5" main.go
```

### TUI 连接 Daemon 失败

1. 确认 Daemon 正在运行
2. 确认 8081 端口监听：`netstat -tlnp | grep 8081`
3. 检查 Daemon 日志

### Linux 无法播放语音

安装音频播放器：
```bash
sudo apt install ffmpeg   # 包含 ffplay
```
