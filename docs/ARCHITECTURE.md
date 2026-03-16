# 技术架构

## 1. 系统总览

```
┌─────────────────────────────────────────────────────────────┐
│                        TUI (Rust)                           │
│                   Ratatui 终端界面客户端                      │
│              可随时启停，不影响微信在线状态                     │
└────────────────────────┬────────────────────────────────────┘
                         │ TCP + JSON-RPC 2.0
                         │ localhost:8081
┌────────────────────────▼────────────────────────────────────┐
│                      Daemon (Go)                            │
│                    后台常驻服务                               │
│  ┌──────────┐ ┌──────────┐ ┌──────────┐ ┌───────────────┐  │
│  │ Account  │ │ Message  │ │ Contact  │ │    Media      │  │
│  │ Manager  │ │ Handler  │ │ Manager  │ │  Downloader   │  │
│  └────┬─────┘ └────┬─────┘ └────┬─────┘ └───────┬───────┘  │
│       │            │            │               │           │
│  ┌────▼────────────▼────────────▼───────────────▼────────┐  │
│  │                   Storage (SQLite)                    │  │
│  │              main.db + accounts/{id}.db               │  │
│  └───────────────────────────────────────────────────────┘  │
│       │                                                     │
│  ┌────▼──────────────────────────────────────────────────┐  │
│  │              openwechat / MockBot                     │  │
│  │           (生产模式 / 测试模式 可切换)                  │  │
│  └───────────────────────────────────────────────────────┘  │
└─────────────────────────────────────────────────────────────┘
```

## 2. Daemon 架构 (Go)

Daemon 是核心服务，负责维持微信连接、处理消息、管理数据。

### 2.1 模块划分

```
daemon/
├── main.go                 # 入口，初始化各模块
├── config/
│   └── config.go           # 配置加载与管理
├── account/
│   ├── manager.go          # 账号生命周期管理
│   ├── login.go            # 登录流程（扫码/热登录/PushLogin）
│   ├── bot_interface.go    # BotInterface 抽象接口
│   └── bot_adapter.go      # openwechat Bot 适配器
├── contact/
│   └── manager.go          # 联系人/群组同步与管理
├── group/
│   └── manager.go          # 群组操作（成员管理、入群等）
├── message/
│   ├── handler.go          # 消息分发与处理（所有消息类型）
│   ├── parser.go           # 消息解析（XML/JSON 提取）
│   ├── recall.go           # 撤回消息处理
│   ├── antirevoke.go       # 防撤回（保存被撤回消息）
│   ├── autoreply.go        # 自动回复规则引擎
│   ├── search.go           # FTS5 全文搜索
│   └── export.go           # 聊天记录导出
├── media/
│   ├── manager.go          # 媒体管理总入口
│   ├── downloader.go       # 并发下载器
│   ├── image.go            # 图片处理（下载、缩略图）
│   ├── voice.go            # 语音处理（下载、格式转换）
│   ├── video.go            # 视频处理（下载、封面提取）
│   └── file.go             # 文件处理
├── storage/
│   ├── database.go         # 数据库连接管理
│   ├── schema_main.go      # 主数据库表结构
│   └── schema_account.go   # 账号数据库表结构（含 FTS5）
├── api/
│   ├── server.go           # TCP 服务器
│   ├── protocol.go         # JSON-RPC 2.0 协议处理
│   ├── handler.go          # API 路由分发
│   ├── account_handlers.go # 账号相关 API
│   └── message_handlers.go # 消息相关 API
├── notification/
│   ├── manager.go          # 通知管理
│   └── notifier.go         # 跨平台桌面通知
├── logger/
│   └── logger.go           # 日志系统
├── backup/
│   └── manager.go          # 备份管理
├── testing/                # 测试模块（非侵入式）
│   ├── mockbot.go          # MockBot 实现
│   ├── mockuser.go         # 模拟用户/联系人
│   ├── mockmessage.go      # 模拟消息
│   ├── testdata.go         # 测试数据管理
│   ├── testdata.json       # 测试数据
│   ├── message_simulator.go# 消息模拟器
│   └── test_login.go       # 测试登录管理器
└── web/                    # Web API（后续扩展）
    ├── server.go
    ├── auth.go
    ├── handlers.go
    └── websocket.go
```

### 2.2 核心接口设计

#### BotInterface

解耦真实微信 Bot 和测试 MockBot：

```go
type BotInterface interface {
    Login() error
    Block() error
    GetCurrentUser() (UserInterface, error)
    SetMessageHandler(func(MessageInterface))
    SetUUIDCallback(func(string))
    Logout() error
}
```

生产模式使用 `RealBotAdapter`（封装 openwechat），测试模式使用 `MockBot`，通过配置文件切换。

### 2.3 消息处理流水线

```
openwechat 消息回调
        │
        ▼
  MessageHandler.Handle(msg)
        │
        ├── 解析消息类型（Text/Image/Voice/Video/Location/Card/...）
        ├── 解析发送者（好友/群组/群内成员）
        ├── 保存到数据库
        ├── 触发媒体下载（图片/语音/视频/文件）
        ├── 检查防撤回（IsRecalled → 保存原消息）
        ├── 检查自动回复规则
        ├── 更新会话列表（最后一条消息、未读数）
        └── 推送给已连接的 TUI 客户端
```

### 2.4 API 设计 (JSON-RPC 2.0)

TUI 通过 TCP 连接 Daemon，使用 JSON-RPC 2.0 协议通信。

#### 账号管理
| 方法 | 说明 |
|------|------|
| `account.login` | 登录（返回二维码 URL） |
| `account.logout` | 登出 |
| `account.list` | 账号列表 |
| `account.status` | 账号状态 |

#### 联系人
| 方法 | 说明 |
|------|------|
| `contact.friends` | 好友列表 |
| `contact.groups` | 群组列表 |
| `contact.group_members` | 群成员列表 |
| `contact.search` | 搜索联系人 |
| `contact.detail` | 用户详情 |
| `contact.set_remark` | 设置好友备注 |
| `contact.agree_friend` | 同意好友请求 |

#### 会话
| 方法 | 说明 |
|------|------|
| `conversation.list` | 会话列表 |
| `conversation.messages` | 获取消息历史 |
| `conversation.mark_read` | 标记已读 |

#### 消息
| 方法 | 说明 |
|------|------|
| `message.send_text` | 发送文本 |
| `message.send_image` | 发送图片 |
| `message.send_video` | 发送视频 |
| `message.send_file` | 发送文件 |
| `message.send_emoticon` | 发送表情 |
| `message.revoke` | 撤回消息 |
| `message.forward` | 转发消息 |

#### 搜索
| 方法 | 说明 |
|------|------|
| `search.messages` | 全文搜索消息 |
| `search.contacts` | 搜索联系人/群组 |

#### 群组操作
| 方法 | 说明 |
|------|------|
| `group.add_member` | 拉好友入群 |
| `group.members` | 群成员列表 |

#### 媒体
| 方法 | 说明 |
|------|------|
| `media.download` | 下载媒体文件 |
| `media.get_path` | 获取本地文件路径 |

#### 推送事件（Daemon → TUI）
| 事件 | 说明 |
|------|------|
| `event.new_message` | 新消息 |
| `event.message_revoked` | 消息被撤回 |
| `event.contact_update` | 联系人更新 |
| `event.account_status` | 账号状态变化 |
| `event.login_qrcode` | 登录二维码 |
| `event.friend_request` | 好友请求 |

---

## 3. TUI 架构 (Rust)

### 3.1 模块划分

```
tui/src/
├── main.rs              # 入口
├── app.rs               # 应用状态管理
├── config.rs            # TUI 配置
├── connection.rs        # TCP 连接与 JSON-RPC 通信
├── event.rs             # 事件循环（键盘+网络）
├── commands.rs          # 命令系统（/login, /search 等）
├── theme.rs             # 主题配色
├── ui/
│   ├── mod.rs           # UI 渲染总入口
│   ├── conversations.rs # 左侧会话列表
│   ├── chat.rs          # 右侧聊天区域
│   ├── search.rs        # 搜索界面
│   ├── help.rs          # 帮助界面
│   ├── command_palette.rs # 命令面板
│   ├── qrcode_display.rs # 二维码显示
│   ├── file_selector.rs # 文件选择器
│   ├── member_selector.rs # 群成员选择器（@提及）
│   └── forward_selector.rs # 转发目标选择器
```

### 3.2 状态管理

```rust
struct App {
    // 当前视图模式
    view_mode: ViewMode,         // Conversations / Chat / Search / ...
    
    // 数据
    conversations: Vec<Conversation>,
    current_conversation: Option<String>,
    messages: Vec<Message>,
    contacts: Vec<Contact>,
    
    // 输入状态
    input: InputState,
    reply_to: Option<MessageId>,
    
    // 连接
    daemon_connection: DaemonConnection,
    
    // 账号（预留多账号）
    current_account: Option<AccountId>,
    accounts: Vec<Account>,
}
```

### 3.3 事件循环

```
┌──────────┐     ┌──────────────┐     ┌──────────────┐
│ 键盘事件  │────>│              │────>│  UI 渲染     │
└──────────┘     │   事件循环    │     └──────────────┘
                 │  (Event Loop) │
┌──────────┐     │              │     ┌──────────────┐
│ Daemon   │────>│              │────>│  状态更新     │
│ 推送事件  │     └──────────────┘     └──────────────┘
└──────────┘
```

---

## 4. 数据存储

### 4.1 目录结构

```
~/.wechat-cli/
├── config.toml                 # 用户配置
├── main.db                     # 主数据库
├── hot_storage.json            # 热登录会话数据
├── accounts/
│   └── {account_id}.db         # 每个账号独立数据库
└── media/
    └── {account_id}/
        ├── images/             # 图片（按哈希前缀分片）
        │   └── thumbs/         # 缩略图
        ├── voices/             # 语音
        ├── videos/             # 视频
        │   └── thumbs/         # 视频封面
        └── files/              # 文件附件
```

### 4.2 主数据库 (main.db)

```sql
-- 账号信息
CREATE TABLE accounts (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    nickname TEXT,
    wxid TEXT,
    status TEXT DEFAULT 'offline',  -- online/offline/expired
    avatar_url TEXT,
    last_login_at TIMESTAMP,
    created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

-- 全局配置
CREATE TABLE settings (
    key TEXT PRIMARY KEY,
    value TEXT
);
```

### 4.3 账号数据库 ({account_id}.db)

```sql
-- 联系人
CREATE TABLE contacts (
    id TEXT PRIMARY KEY,          -- user.ID()
    username TEXT,                -- 当前会话 UserName
    nickname TEXT,
    remark_name TEXT,
    avatar_url TEXT,
    type TEXT,                    -- friend/group/mp
    sex INTEGER,
    province TEXT,
    city TEXT,
    signature TEXT,
    updated_at TIMESTAMP
);

-- 群成员
CREATE TABLE group_members (
    group_id TEXT,
    user_id TEXT,
    display_name TEXT,
    PRIMARY KEY (group_id, user_id)
);

-- 会话
CREATE TABLE conversations (
    id TEXT PRIMARY KEY,          -- 联系人 ID
    display_name TEXT,
    type TEXT,                    -- private/group
    last_message TEXT,
    last_message_at TIMESTAMP,
    unread_count INTEGER DEFAULT 0,
    is_pinned INTEGER DEFAULT 0,
    draft TEXT,
    updated_at TIMESTAMP
);

-- 消息
CREATE TABLE messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    conversation_id TEXT NOT NULL,
    sender_id TEXT,
    sender_name TEXT,
    msg_type TEXT,                -- text/image/voice/video/location/card/
                                 -- file/emoticon/system/transfer/redpacket/
                                 -- tickle/friend_request/join_group
    content TEXT,
    raw_content TEXT,             -- 原始消息内容
    media_url TEXT,               -- 媒体文件远程 URL
    media_local_path TEXT,        -- 媒体文件本地路径
    reply_to_id INTEGER,          -- 引用回复目标消息 ID
    is_from_self INTEGER DEFAULT 0,
    is_revoked INTEGER DEFAULT 0,
    revoked_at TIMESTAMP,
    revoked_original TEXT,        -- 撤回前的原始内容
    extra_data TEXT,              -- JSON 扩展字段（名片信息、位置信息等）
    send_status TEXT DEFAULT 'sent', -- sending/sent/failed
    created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX idx_messages_conversation ON messages(conversation_id, created_at);
CREATE INDEX idx_messages_sender ON messages(sender_id);

-- FTS5 全文搜索
CREATE VIRTUAL TABLE messages_fts USING fts5(
    content,
    content=messages,
    content_rowid=id
);

-- FTS5 同步触发器
CREATE TRIGGER messages_fts_insert AFTER INSERT ON messages BEGIN
    INSERT INTO messages_fts(rowid, content) VALUES (new.id, new.content);
END;

CREATE TRIGGER messages_fts_delete AFTER DELETE ON messages BEGIN
    INSERT INTO messages_fts(messages_fts, rowid, content)
    VALUES('delete', old.id, old.content);
END;

-- 媒体元数据
CREATE TABLE media (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    message_id INTEGER,
    type TEXT,                    -- image/voice/video/file
    original_name TEXT,
    local_path TEXT,
    file_size INTEGER,
    mime_type TEXT,
    width INTEGER,
    height INTEGER,
    duration INTEGER,             -- 语音/视频时长（秒）
    thumbnail_path TEXT,
    download_status TEXT DEFAULT 'pending', -- pending/downloading/done/failed
    created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

-- 自动回复规则
CREATE TABLE auto_reply_rules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT,
    enabled INTEGER DEFAULT 1,
    trigger_type TEXT,            -- keyword/regex/time/sender
    trigger_value TEXT,
    reply_type TEXT,              -- text/image/file
    reply_content TEXT,
    delay_seconds INTEGER DEFAULT 0,
    priority INTEGER DEFAULT 0,
    created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);
```

---

## 5. 通信协议

### 5.1 传输层

TCP 连接，帧格式：

```
[4 bytes: payload length (big-endian)] [payload (JSON)]
```

### 5.2 JSON-RPC 2.0

请求：
```json
{
    "jsonrpc": "2.0",
    "id": 1,
    "method": "message.send_text",
    "params": {
        "conversation_id": "xxx",
        "content": "你好"
    }
}
```

响应：
```json
{
    "jsonrpc": "2.0",
    "id": 1,
    "result": {
        "message_id": 123,
        "sent_at": "2026-03-16T14:30:00+08:00"
    }
}
```

推送事件（无 id 字段）：
```json
{
    "jsonrpc": "2.0",
    "method": "event.new_message",
    "params": {
        "conversation_id": "xxx",
        "message": { ... }
    }
}
```

---

## 6. 测试模式架构

### 6.1 设计原则

- 完全非侵入式：通过配置开关和接口注入
- 生产代码零修改：测试逻辑通过 `if cfg.Testing.Enabled` 分支隔离
- 独立数据目录：`data/test/` 与生产数据隔离

### 6.2 模式切换

```
config.toml                    config.test.toml
┌──────────────────┐           ┌──────────────────┐
│ [testing]        │           │ [testing]        │
│ enabled = false  │           │ enabled = true   │
└────────┬─────────┘           └────────┬─────────┘
         │                              │
         ▼                              ▼
   RealBotAdapter                   MockBot
   (openwechat)                (模拟数据，零风险)
```

### 6.3 MockBot 能力

- 模拟二维码登录（自动完成）
- 模拟联系人/群组列表（来自 testdata.json）
- 定时发送模拟消息（可配置间隔）
- 消息发送记录到日志（不连接微信服务器）
- 覆盖所有消息类型的模拟

---

## 7. 后续 Web 扩展预留

当前架构已预留 Web 扩展能力：

```
daemon/web/
├── server.go       # HTTP 服务器 (Gin)
├── auth.go         # JWT 认证
├── handlers.go     # REST API 处理
└── websocket.go    # WebSocket 实时推送
```

Web 客户端复用 Daemon 的全部业务逻辑，只需实现 HTTP/WebSocket API 层。TUI 使用 TCP + JSON-RPC，Web 使用 HTTP REST + WebSocket，共享同一套后端服务。
