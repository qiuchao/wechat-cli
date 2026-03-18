# 开发指南

## 1. 环境准备

### 1.1 必需依赖

| 工具 | 最低版本 | 用途 |
|------|---------|------|
| Go | 1.21+ | Daemon 后端 |
| Rust | 1.75+ | TUI 客户端 |
| GCC | - | CGO 编译（SQLite FTS5 需要） |

### 1.2 GCC 安装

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

### 2.1 一键构建（Daemon + TUI）

```bash
make build
```

### 2.2 分别构建

```bash
# Daemon（启用 FTS5 全文搜索，必须带 -tags fts5）
make build-daemon
# 或手动：
cd daemon && CGO_ENABLED=1 go build -tags "fts5" -ldflags="-s -w" -o ../bin/wechat-daemon .

# TUI
make build-tui
# 或手动：
cd tui && cargo build --release && cp target/release/wechat-tui ../bin/
```

编译产物输出到 `bin/`：`bin/wechat-daemon`、`bin/wechat-tui`。

### 2.3 发布部署

发布目录为 `~/Applications/wechat-cli/`：

```bash
# 编译并部署（首次，会自动复制配置文件）
make deploy-prod

# 强制覆盖配置文件重新部署
make deploy-prod-force
```

部署完成后启动 daemon：
```bash
cd ~/Applications/wechat-cli
nohup ./wechat-daemon > wechat-daemon.log 2>&1 &
```

---

## 3. 测试模式

### 3.1 为什么需要测试模式

- 频繁登录微信会触发风控，可能被封号
- 开发阶段不需要真实微信连接
- 测试模式提供完整模拟环境，零风险

### 3.2 启动测试模式

终端 1（Daemon）：
```bash
./bin/wechat-daemon --config config.test.toml
# 或开发时热运行：
cd daemon && CGO_ENABLED=1 go run -tags "fts5" main.go --config ../config.test.toml
```

终端 2（TUI，需用户自行启动）：
```bash
./bin/wechat-tui
```

### 3.3 测试模式 vs 生产模式

| 特性 | 测试模式 | 生产模式 |
|------|---------|---------|
| 登录方式 | 自动登录（auto_login=true） | 扫码 / PushLogin / HotLogin |
| 联系人 | testdata.json 预定义数据 | 真实微信联系人 |
| 消息接收 | MessageSimulator 定时模拟 | 真实微信消息 |
| 消息发送 | 记录日志，不发送 | 发送到微信服务器 |
| 数据目录 | `data/test/` | `~/.wechat-cli-prod/` |
| API 端口 | 8081 | 8082 |
| 网络依赖 | 不需要 | 需要 |
| 封号风险 | 零 | 频繁登录有风险 |

### 3.4 测试配置（config.test.toml）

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
message_interval = 15   # 模拟消息间隔（秒）

[login]
hot_login_enabled = false
push_login_enabled = false
desktop_mode = false

[media]
download_dir = "data/test/media"
concurrency = 1
auto_download = false
```

### 3.5 自定义测试数据

编辑 `daemon/testing/testdata.json`（contacts/groups/messages 三个字段）：

```json
{
  "contacts": [
    { "id": "user_001", "name": "张三", "nickname": "张三", "type": "friend" }
  ],
  "groups": [
    { "id": "group_001", "name": "项目讨论组", "members": ["user_001"] }
  ],
  "messages": [
    { "from": "user_001", "to": "mock_self", "type": 1, "content": "你好！" }
  ]
}
```

---

## 4. 实际项目结构

```
wechat-cli/
├── bin/                    # 编译产物（gitignore）
├── daemon/                 # Go 后端服务
│   ├── main.go
│   ├── account/            # 账号管理（登录/登出/重连/状态）
│   ├── api/                # TCP API 服务器（JSON-RPC 2.0）
│   ├── config/             # 配置管理（TOML）
│   ├── logger/             # 日志（slog 封装）
│   ├── storage/            # 数据库（SQLite WAL + FTS5）
│   ├── testing/            # 测试模块（MockBot + Simulator）
│   ├── types/              # 公共类型（BotInterface）
│   └── wechat/             # openwechat 封装（RealBot + 媒体下载 + UTF-8 修复）
├── tui/                    # Rust TUI 客户端
│   └── src/
│       ├── ui/             # UI 组件（会话/聊天/联系人/自动回复/好友请求）
│       ├── app.rs          # 应用状态与业务逻辑
│       ├── clipboard.rs    # 系统剪贴板
│       ├── config.rs       # TUI 配置（tui.toml）
│       ├── connection.rs   # Daemon TCP 通信
│       ├── event.rs        # 事件定义
│       ├── theme.rs        # 主题系统
│       └── main.rs         # 入口
├── data/                   # 测试数据目录（gitignore 生产数据）
│   └── test/
├── docs/                   # 文档
├── config.example.toml     # 配置示例
├── config.prod.toml        # 生产配置（端口 8082，Web 模式）
├── config.test.toml        # 测试配置（端口 8081，MockBot）
├── tui.prod.toml           # TUI 生产配置
└── Makefile
```

---

## 5. 开发流程

### 5.1 日常开发（推荐）

1. 始终使用测试模式开发，零封号风险
2. 终端 1：`./bin/wechat-daemon --config config.test.toml`
3. 终端 2：用户自行运行 `./bin/wechat-tui`
4. 修改 Daemon 代码后重新 `make build-daemon` 并重启
5. 修改 TUI 代码后 `make build-tui`，告知用户重新运行 `./bin/wechat-tui`

### 5.2 真实微信测试

仅在功能开发完毕、需验证真实微信兼容性时使用：

```bash
# 生产模式（自动加载 config.prod.toml）
./bin/wechat-daemon
```

**注意：不要使用 `desktop_mode = true`，会被微信检测为异常登录导致封号。**

### 5.3 Daemon 重启操作

```bash
# 重新构建并重启
make build-daemon && pkill -f wechat-daemon; sleep 0.5 && nohup ./bin/wechat-daemon > /tmp/wechat-daemon.log 2>&1 &

# 查看日志
cat /tmp/wechat-daemon.log
```

### 5.4 数据库检查

```bash
# 生产数据
sqlite3 ~/.wechat-cli-prod/main.db "SELECT id, name, nickname, status FROM accounts;"
sqlite3 ~/.wechat-cli-prod/accounts/acc_default.db "SELECT COUNT(*) FROM messages;"

# 全文搜索测试
sqlite3 ~/.wechat-cli-prod/accounts/acc_default.db \
  "SELECT content FROM messages WHERE id IN (SELECT rowid FROM messages_fts WHERE messages_fts MATCH '关键词');"

# 测试数据
sqlite3 data/test/main.db "SELECT * FROM accounts;"
```

### 5.5 代码格式化

```bash
# Go
cd daemon && go fmt ./...

# Rust
cd tui && cargo fmt
```

---

## 6. 常见问题

### 编译时提示 "gcc: command not found"

安装 GCC，FTS5 需要 CGO 编译，参见 1.2 节。

### SQLite "no such module: fts5"

确保编译时带上 `-tags "fts5"`：
```bash
CGO_ENABLED=1 go build -tags "fts5" main.go
```

### TUI 连接 Daemon 失败

1. 确认 Daemon 正在运行
2. 确认端口监听（测试模式 8081，生产模式 8082）：`lsof -i :8082`
3. 检查 TUI 配置文件中的 `daemon_addr` 是否与 Daemon 端口一致
4. 查看 Daemon 日志

### 登录后提示"异常登录"或被封号

- 确认 `config.prod.toml` 中 `desktop_mode = false`
- 不要频繁扫码登录，使用热登录（`hot_login_enabled = true`）
- 开发阶段使用测试模式，不消耗真实账号
