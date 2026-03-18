# 技术架构

## 1. 系统总览

```
┌─────────────────────────────────────────────────────────────┐
│                        TUI (Rust)                           │
│                   Ratatui 终端界面客户端                      │
│              可随时启停，不影响微信在线状态                     │
└────────────────────────┬────────────────────────────────────┘
                         │ TCP + JSON-RPC 2.0
                         │ localhost:8082 (生产) / 8081 (测试)
┌────────────────────────▼────────────────────────────────────┐
│                      Daemon (Go)                            │
│                    后台常驻服务                               │
│  ┌──────────────┐ ┌──────────────┐ ┌──────────────────────┐  │
│  │   account/   │ │    api/      │ │      wechat/         │  │
│  │   Manager    │ │   Handler    │ │  RealBot + Storage   │  │
│  └──────┬───────┘ └──────┬───────┘ └──────────┬───────────┘  │
│         │               │                     │             │
│  ┌──────▼───────────────▼─────────────────────▼──────────┐  │
│  │                   storage/                             │  │
│  │          main.db + accounts/{id}.db (SQLite WAL)      │  │
│  └───────────────────────────────────────────────────────┘  │
│         │                                                   │
│  ┌──────▼───────────────────────────────────────────────┐  │
│  │           openwechat (Web 模式) / MockBot             │  │
│  │           + utf8SanitizingTransport (XML 修复)        │  │
│  └──────────────────────────────────────────────────────┘  │
└─────────────────────────────────────────────────────────────┘
```

## 2. Daemon 架构 (Go)

### 2.1 实际目录结构

```
daemon/
├── main.go                 # 入口：初始化 DB、AccountManager、API Server
├── config/
│   └── config.go           # 配置加载（TOML），支持 config.prod.toml 自动发现
├── account/
│   ├── manager.go          # 账号生命周期：Login/Logout/Restore/AutoRelogin
│   └── bot_interface.go    # BotInterface 抽象（Login/Logout/IsAlive）
├── api/
│   ├── server.go           # TCP 服务器，帧编解码，客户端连接管理
│   ├── protocol.go         # JSON-RPC 2.0 帧格式：Request/Response/Event
│   └── handler.go          # 所有 RPC 方法路由与实现（40+ 方法）
├── wechat/
│   ├── realbot.go          # openwechat 封装：Login/LoginAutoOnly/消息回调
│   ├── storage.go          # DBHotReloadStorage：会话数据存入 main.db
│   ├── media.go            # MediaDownloader：并发异步媒体下载
│   └── utf8transport.go    # HTTP Transport：修复 Web 模式 XML UTF-8 错误
├── storage/
│   ├── database.go         # DBManager：SQLite 连接管理（WAL + 连接池）
│   └── schema.go           # 建表语句：main.db 和账号 DB 的完整 schema
├── types/
│   └── bot.go              # 公共类型：BotInterface、UserInfo
├── logger/
│   └── logger.go           # 日志系统（slog 封装）
└── testing/
    ├── mockbot.go          # MockBot：实现 BotInterface，无需真实微信
    ├── simulator.go        # MessageSimulator：定时产生模拟消息
    └── testdata.go         # 测试数据加载（testdata.json）
```

### 2.2 核心接口

#### BotInterface（`types/bot.go`）

```go
type BotInterface interface {
    Login() error
    GetCurrentUser() (UserInfo, error)
    Logout() error
    IsAlive() bool
}
```

生产模式：`wechat.RealBot`（封装 openwechat）  
测试模式：`testing.MockBot`（不连接微信服务器）

#### AccountContext（`account/manager.go`）

每个账号运行时状态，包含 Bot 实例、下载器、最后消息记录：

```go
type AccountContext struct {
    ID        string
    Name      string
    Nickname  string
    WxID      string
    Status    string          // logging_in / online / offline / reconnecting / login_failed
    Bot       BotInterface
    RealBot   *wechat.RealBot
    downloader *wechat.MediaDownloader
    lastMsgPerConv map[string]*openwechat.Message
}
```

### 2.3 登录流程

```
account.login RPC
        │
        ▼
realLogin()  → 异步启动 goroutine，立即返回 account_id
        │
        ▼ (goroutine)
RealBot.Login()
        │
        ├── 1. 检查 DBHotReloadStorage.HasData()
        │        ├── 有数据 → PushLogin (DoNothingBotLoginOption)
        │        │                └── 成功 → 登录完成
        │        └── 无数据 → 跳过
        │
        ├── 2. HotLogin (DoNothingBotLoginOption)
        │        └── 成功 → 登录完成
        │
        └── 3. 扫码登录（QR Code）
                 ├── UUIDCallback → 广播 event.login_qrcode → TUI 显示二维码
                 ├── ScanCallBack → 广播 event.login_scanned
                 └── LoginCallBack → 广播 event.login_confirmed
                          └── bot.Login() 返回
                                   └── OnLogin → 保存会话、同步联系人、广播 online
```

断线后自动重连（指数退避，最多 3 次）：

```
OnLogout 触发
        │
        ▼
DumpHotReloadStorage() → 保存会话
        │
        ▼
attemptAutoRelogin() → goroutine（3 次重试：5s / 15s / 30s）
        │
        └── RealBot.LoginAutoOnly()
                 ├── PushLogin → 成功 → online
                 └── HotLogin → 成功 → online
                          └── 全部失败 → 状态改为 offline
```

### 2.4 消息处理流水线

```
openwechat 消息回调 (handleMessage)
        │
        ▼ (panic recover 保护)
convertMessage()
        │
        ├── 判断消息类型（text/image/voice/video/file/emoticon/
        │               card/location/redpacket/transfer/tickle/
        │               recalled/article/voip/group_rename/friend_add/system）
        ├── 解析发送者（个人 / 群内成员）
        └── 填充 WeChatMessage 结构
                │
                ▼
handleRealMessage() (panic recover 保护)
        │
        ├── 保存消息到 messages 表
        ├── UPSERT conversation（更新 last_message / unread_count）
        ├── 检查自动回复规则（auto_replies 表）
        ├── 触发媒体异步下载（MediaDownloader）
        ├── 广播 event.new_message → 已连接 TUI 客户端
        └── 广播 event.conversation_updated
```

### 2.5 Web 模式 UTF-8 修复

`wechat/utf8transport.go` 实现了 `http.RoundTripper`，注入到 openwechat 的 HTTP Client：

- 拦截 Content-Type 含 `xml` / `text/plain` 的响应，以及 `webwxnewloginpage` 路径
- 读取完整响应体，检测并替换无效 UTF-8 字节为 `?`
- 修复 Web 模式下 "XML syntax error: invalid UTF-8" 登录失败问题

---

## 3. TUI 架构 (Rust)

### 3.1 实际目录结构

```
tui/src/
├── main.rs              # 入口：连接 Daemon、事件循环、渲染
├── app.rs               # 应用状态管理（App struct，所有业务逻辑）
├── config.rs            # TUI 配置加载（tui.toml / tui.prod.toml）
├── connection.rs        # TCP 连接与 JSON-RPC 帧收发
├── event.rs             # 事件定义（键盘 / Daemon 推送）
├── theme.rs             # 主题系统（内置 4 套 + 自定义 TOML）
├── clipboard.rs         # 系统剪贴板支持
└── ui/
    ├── mod.rs           # UI 渲染总入口
    ├── conversations.rs # 左侧会话列表面板
    ├── chat.rs          # 右侧聊天区域（消息气泡、输入框）
    ├── contacts.rs      # 联系人列表面板
    ├── auto_reply.rs    # 自动回复管理面板
    └── friend_requests.rs # 好友请求面板
```

### 3.2 事件循环

```
┌──────────┐     ┌──────────────────┐     ┌──────────────┐
│ 键盘事件  │────>│                  │────>│  状态更新     │
└──────────┘     │    main.rs       │     └──────┬───────┘
                 │  (tokio 异步)    │            │
┌──────────┐     │                  │     ┌──────▼───────┐
│ Daemon   │────>│                  │────>│  UI 渲染     │
│ 推送事件  │     └──────────────────┘     │  (Ratatui)   │
└──────────┘                              └──────────────┘
```

### 3.3 启动流程

1. 连接 Daemon TCP（默认 `127.0.0.1:8082`）
2. 调用 `account.list` 查询账号状态
3. 若有 `online` 账号 → 直接进入主界面，加载会话列表
4. 若无在线账号 → 调用 `account.login` → 等待 `event.login_qrcode` 事件显示二维码
5. 监听 `event.account_status` 处理重连/离线/登录失败状态变化

---

## 4. 数据存储

### 4.1 目录结构

生产环境（`config.prod.toml`）：
```
~/.wechat-cli-prod/
├── main.db                     # 主数据库
└── accounts/
    └── {account_id}.db         # 每个账号独立数据库
```

测试环境（`config.test.toml`）：
```
data/test/
├── main.db
└── accounts/
    └── {account_id}.db
```

媒体文件存放在配置的 `media.download_dir`（生产默认 `~/.wechat-cli-prod/media`）。

### 4.2 主数据库 (main.db)

```sql
-- 账号信息
CREATE TABLE accounts (
    id TEXT PRIMARY KEY,
    name TEXT,
    nickname TEXT,
    wxid TEXT,
    status TEXT DEFAULT 'offline',   -- logging_in/online/offline/reconnecting/login_failed
    avatar_url TEXT,
    last_login_at TIMESTAMP,
    created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

-- 全局配置
CREATE TABLE settings (
    key TEXT PRIMARY KEY,
    value TEXT
);

-- 热登录会话数据（替代文件存储，多账号统一管理）
CREATE TABLE hot_reload_storage (
    account_id TEXT PRIMARY KEY,
    data BLOB,
    updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);
```

### 4.3 账号数据库 ({account_id}.db)

```sql
-- 联系人（含好友/群组/公众号）
CREATE TABLE contacts (
    id TEXT PRIMARY KEY,
    username TEXT,
    nickname TEXT,
    remark_name TEXT,
    avatar_url TEXT,
    type TEXT,                    -- friend/group/official
    signature TEXT,
    sex INTEGER DEFAULT 0,
    province TEXT,
    city TEXT,
    country TEXT,
    star INTEGER DEFAULT 0,
    updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

-- 会话列表
CREATE TABLE conversations (
    id TEXT PRIMARY KEY,
    display_name TEXT,
    type TEXT,                    -- private/group
    last_message TEXT,
    last_message_at TIMESTAMP,
    unread_count INTEGER DEFAULT 0,
    is_pinned INTEGER DEFAULT 0,
    is_muted INTEGER DEFAULT 0,
    draft TEXT,
    updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

-- 消息
CREATE TABLE messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    conversation_id TEXT NOT NULL,
    sender_id TEXT,
    sender_name TEXT,
    msg_type TEXT,                -- text/image/voice/video/file/emoticon/
                                 -- card/location/redpacket/transfer/tickle/
                                 -- recalled/article/voip/group_rename/friend_add/system
    content TEXT,
    media_url TEXT,
    media_local_path TEXT,
    reply_to_id INTEGER,
    is_from_self INTEGER DEFAULT 0,
    is_revoked INTEGER DEFAULT 0,
    original_content TEXT,        -- 撤回前的原始内容
    extra_data TEXT,              -- JSON 扩展字段
    send_status TEXT DEFAULT 'sent', -- sent/failed
    created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX idx_messages_conversation ON messages(conversation_id);
CREATE INDEX idx_messages_created_at ON messages(created_at);

-- FTS5 全文搜索（编译时启用 -tags fts5）
CREATE VIRTUAL TABLE messages_fts USING fts5(
    content,
    content='messages',
    content_rowid='id'
);

-- 媒体元数据
CREATE TABLE media (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    message_id INTEGER,
    type TEXT,                    -- image/voice/video/file
    local_path TEXT,
    file_size INTEGER,
    download_status TEXT DEFAULT 'pending', -- pending/done/failed
    created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

-- 好友请求
CREATE TABLE friend_requests (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    from_id TEXT NOT NULL,
    from_name TEXT,
    from_avatar TEXT,
    hello_msg TEXT,
    status TEXT DEFAULT 'pending', -- pending/agreed/rejected
    created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

-- 自动回复规则
CREATE TABLE auto_replies (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    pattern TEXT NOT NULL,
    reply TEXT NOT NULL,
    match_type TEXT DEFAULT 'keyword', -- keyword/prefix/exact/regex
    reply_type TEXT DEFAULT 'text',    -- text/image/file
    enabled INTEGER DEFAULT 1,
    created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

-- 免打扰设置（单行）
CREATE TABLE dnd_settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    enabled INTEGER DEFAULT 0,
    start_time TEXT DEFAULT '23:00',
    end_time TEXT DEFAULT '07:00'
);

-- 按会话的通知设置
CREATE TABLE notification_settings (
    conversation_id TEXT PRIMARY KEY,
    notify_mode TEXT DEFAULT 'default',
    sound_enabled INTEGER DEFAULT 1,
    preview_enabled INTEGER DEFAULT 1
);
```

SQLite 配置：`WAL` 日志模式 + `busy_timeout=5000` + `_synchronous=NORMAL` + `SetMaxOpenConns(1)`（单写者）。

---

## 5. 通信协议

### 5.1 传输层

TCP 连接，帧格式（`api/protocol.go`）：

```
[4 bytes: payload length (big-endian uint32)] [payload (JSON)]
```

### 5.2 JSON-RPC 2.0

请求（TUI → Daemon）：
```json
{
    "jsonrpc": "2.0",
    "id": 1,
    "method": "message.send_text",
    "params": {
        "account_id": "acc_default",
        "conversation_id": "xxx",
        "content": "你好"
    }
}
```

成功响应：
```json
{
    "jsonrpc": "2.0",
    "id": 1,
    "result": {
        "message_id": 123
    }
}
```

错误响应：
```json
{
    "jsonrpc": "2.0",
    "id": 1,
    "error": {
        "code": -32000,
        "message": "account not found"
    }
}
```

推送事件（Daemon → TUI，无 `id` 字段）：
```json
{
    "jsonrpc": "2.0",
    "method": "event.new_message",
    "params": {
        "account_id": "acc_default",
        "message": { ... }
    }
}
```

### 5.3 完整 RPC 方法列表

#### 账号管理
| 方法 | 说明 |
|------|------|
| `ping` | 心跳检测 |
| `account.login` | 登录（异步，二维码通过事件推送） |
| `account.logout` | 登出 |
| `account.list` | 账号列表 |
| `account.switch` | 切换当前账号 |
| `login.config` | 查询登录配置（模式/存储方式等） |
| `session.dump` | 手动保存热登录会话数据 |

#### 会话
| 方法 | 说明 |
|------|------|
| `conversation.list` | 会话列表 |
| `conversation.messages` | 消息历史（分页，`before_id` 参数） |
| `conversation.mark_read` | 标记已读 |
| `conversation.save_draft` | 保存草稿 |
| `conversation.info` | 会话统计（消息数、类型分布等） |
| `conversation.pin` | 置顶/取消置顶 |
| `conversation.mute` | 静音/取消静音 |

#### 消息
| 方法 | 说明 |
|------|------|
| `message.send_text` | 发送文本（支持 `reply_to_id`） |
| `message.send_image` | 发送图片 |
| `message.send_file` | 发送文件 |
| `message.send_video` | 发送视频 |
| `message.send_emoticon` | 发送表情（md5 或文件路径） |
| `message.revoke` | 撤回消息 |
| `message.retry` | 重发失败消息 |
| `message.batch_send` | 批量发送（群发） |
| `message.search` | 全文搜索（FTS5 + 过滤条件） |
| `message.export` | 导出聊天记录（json/html/csv） |

#### 联系人
| 方法 | 说明 |
|------|------|
| `contact.list` | 联系人列表（好友/群/公众号） |
| `contact.members` | 群内发言过的成员 |
| `contact.group_members_full` | 群成员完整列表 |
| `contact.set_remark` | 设置好友备注 |
| `contact.save_avatar` | 下载保存头像 |
| `contact.pin` | 置顶联系人 |

#### 好友请求
| 方法 | 说明 |
|------|------|
| `friend_request.list` | 好友请求列表 |
| `friend_request.agree` | 同意好友请求 |
| `friend_request.reject` | 拒绝好友请求 |

#### 群组
| 方法 | 说明 |
|------|------|
| `group.invite` | 拉好友入群 |
| `group.create` | 创建群组 |

#### 自动回复
| 方法 | 说明 |
|------|------|
| `auto_reply.list` | 自动回复规则列表 |
| `auto_reply.add` | 新增规则 |
| `auto_reply.delete` | 删除规则 |
| `auto_reply.toggle` | 启用/禁用规则 |

#### 通知与免打扰
| 方法 | 说明 |
|------|------|
| `notification.get` | 获取会话通知设置 |
| `notification.set` | 设置会话通知偏好 |
| `dnd.get` | 获取免打扰设置 |
| `dnd.set` | 设置免打扰时段 |

#### 其他
| 方法 | 说明 |
|------|------|
| `emoji.list` | 获取所有内置表情名称（108 个） |

### 5.4 推送事件（Daemon → TUI）

| 事件 | 说明 |
|------|------|
| `event.login_qrcode` | 登录二维码 URL |
| `event.login_scanned` | 用户已扫码 |
| `event.login_confirmed` | 用户已在手机确认 |
| `event.account_status` | 账号状态变化（online/offline/reconnecting/login_failed） |
| `event.new_message` | 新消息 |
| `event.conversation_updated` | 会话更新（最后消息、未读数） |
| `event.friend_request` | 新好友请求 |

---

## 6. 测试模式架构

### 6.1 设计原则

- 完全非侵入式：通过 `cfg.Testing.Enabled` 分支切换，生产代码零修改
- 独立数据目录：`data/test/` 与生产数据隔离
- MockBot 实现 `BotInterface`，无需连接微信服务器

### 6.2 模式切换

```
config.prod.toml              config.test.toml
┌──────────────────┐          ┌──────────────────┐
│ [testing]        │          │ [testing]        │
│ enabled = false  │          │ enabled = true   │
│ port = 8082      │          │ port = 8081      │
└────────┬─────────┘          └────────┬─────────┘
         │                             │
         ▼                             ▼
   wechat.RealBot               testing.MockBot
   (openwechat Web 模式)        (模拟数据，零风险)
   utf8SanitizingTransport
   DBHotReloadStorage
```

### 6.3 MockBot 能力

- 模拟扫码登录（`auto_login = true` 时自动完成）
- 模拟联系人/群组数据（来自 `testdata.json`）
- `MessageSimulator` 定时发送模拟消息（可配置间隔，默认 15 秒）
- 消息发送只记录日志，不连接微信服务器
