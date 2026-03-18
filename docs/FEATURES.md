# 功能清单与开发计划

## 功能状态说明

- ✅ 已完成
- 🔄 部分完成
- ⏳ 待开发
- 📋 预留设计

---

## Phase 0: 基础框架 ✅

### 0.1 Daemon 基础 ✅
- [x] 项目结构搭建
- [x] 配置系统（TOML）
- [x] 日志系统
- [x] SQLite 数据库初始化（含 FTS5）
- [x] TCP API 服务器（JSON-RPC 2.0）
- [x] openwechat 集成（RealBot 封装，真实登录）

### 0.2 TUI 基础 ✅
- [x] Ratatui 框架搭建
- [x] TCP 连接 Daemon
- [x] 事件循环（键盘 + 网络）
- [x] 基础界面布局（左右分栏）
- [x] 主题系统（深色/浅色/Solarized/Nord 多主题 + 自定义TOML主题）

### 0.3 账号管理 ✅
- [x] 扫码登录流程（真实 openwechat 登录）
- [x] 二维码 TUI 显示（Unicode 字符渲染）
- [x] 账号状态管理
- [x] 登出
- [x] 测试模式自动登录

### 0.4 测试模块 ✅
- [x] BotInterface 抽象
- [x] MockBot 实现
- [x] 测试数据加载（testdata.json）
- [x] 消息模拟器（定时自动发消息）
- [x] 配置开关切换

---

## Phase 1: 消息核心 ✅

### 1.1 消息接收 ✅
- [x] 文本消息处理
- [x] 图片/语音/视频/文件消息下载（MediaDownloader 并发下载器）
- [x] 消息存储到 SQLite
- [x] 会话列表自动更新（实时事件推送）
- [x] 未读消息计数

### 1.2 消息发送 ✅
- [x] 发送文本消息
- [x] 发送图片（路径）
- [x] 发送文件（路径）
- [x] 文件选择器（/pick 命令列出当前目录文件）

### 1.3 高级消息功能 ✅
- [x] @提及（群聊成员选择器）
- [x] 引用回复
- [x] 消息转发（支持多选会话）

### 1.4 媒体处理 ✅
- [x] 图片下载 + 缩略图生成
- [x] 语音下载 + 跨平台播放
- [x] 视频下载 + 封面提取
- [x] 文件下载（分块）
- [x] 并发下载器（可配置并发数）

---

## Phase 2: 完整消息类型支持 ✅

### 2.1 位置消息 ✅
- [x] 接收位置消息，解析经纬度和地址（`msg.IsLocation()`）
- [x] TUI 显示：`[位置]`
- [x] 存储位置信息（content + URL）

### 2.2 名片消息 ✅
- [x] 接收名片消息（`msg.IsCard()`）
- [x] TUI 显示：`[名片]`
- [x] 存储名片信息

### 2.3 好友请求 ✅
- [x] 接收好友添加请求消息（`msg.IsFriendAdd()`）
- [x] TUI 通知 + 操作选项（同意/忽略）
- [x] 调用 `msg.Agree()` 同意添加（真实 openwechat 接入）
- [x] 显示验证消息内容

### 2.4 撤回消息处理 ✅
- [x] 检测 `msg.IsRecalled()`
- [x] 通过 `msg.RevokeMsg()` 获取被撤回消息的原始内容
- [x] 数据库标记 `is_revoked = true`，保存原始内容
- [x] TUI 显示：`[已撤回] 原消息: "xxx"`
- [x] 可配置是否显示撤回消息

### 2.5 系统消息 ✅
- [x] 接收系统通知
- [x] TUI 居中显示系统消息（不同于普通聊天气泡）

### 2.6 红包/转账 ✅
- [x] 接收微信转账通知 (`IsTransferAccounts`)
- [x] 接收红包通知 (`IsSendRedPacket`)
- [x] TUI 显示：`🧧 [红包]` / `💰 [转账]`
- [x] 注意：openwechat 不能领取红包，仅显示通知

### 2.7 拍一拍 ✅
- [x] 检测 `msg.IsTickled()`
- [x] TUI 显示拍一拍消息

### 2.8 群成员变动 ✅
- [x] 检测 `msg.IsJoinGroup()`
- [x] TUI 显示群成员变动系统消息

### 2.9 表情消息 ✅
- [x] 接收表情消息 (`msg.IsEmoticon()`)
- [x] 发送视频消息 (`SendVideo` / `message.send_video` API)
- [x] TUI 显示：`[表情]`

---

## Phase 3: 联系人与群组管理 ✅

### 3.1 联系人管理 ✅
- [x] 好友列表展示（分组：好友/群组/公众号）
- [x] 搜索好友（昵称/备注/微信号）
- [x] 设置好友备注 (`SetRemarkName`)
- [x] 查看好友详情（详细资料页）
- [x] 头像 URL 存储（avatar_url 字段已持久化）

### 3.2 群组管理 ✅
- [x] 群组列表展示
- [x] 搜索群组
- [x] 查看群成员列表
- [x] 拉好友入群 (`AddFriendsIn` / `/invite` 命令)

### 3.3 公众号 ✅
- [x] 公众号列表展示（联系人分类 + 📢图标）
- [x] 公众号同步 (`self.Mps()`)
- [x] 公众号消息显示

### 3.4 文件传输助手 ✅
- [x] 自动识别文件传输助手 (`filehelper`)
- [x] 快速发送命令 `/file <内容>`
- [x] 快速切换到文件传输助手会话 `/file`

---

## Phase 4: 登录增强 ✅

### 4.1 热登录 ✅
- [x] 配置框架（config 结构、API）
- [x] 实现 `HotLogin` 会话持久化（DBHotReloadStorage）
- [x] 会话数据存储在 main.db 的 hot_reload_storage 表中
- [x] 重启 Daemon 免扫码

### 4.2 免扫码登录 ✅
- [x] 实现 `PushLogin` 手机确认登录
- [x] 首次失败自动降级为扫码登录

### 4.3 桌面模式 ✅
- [x] 支持 `openwechat.Desktop` 模式
- [x] 配置项控制是否启用（`login.desktop_mode`）

### 4.4 自动重连 ✅
- [x] 检测连接断开
- [x] 自动尝试重连（热登录优先）
- [x] 重连失败通知用户重新扫码

---

## Phase 5: 搜索与数据 ✅

### 5.1 全文搜索增强 ✅
- [x] 全局搜索（联系人 + 消息 + 群组）
- [x] 会话内搜索（当前会话消息）
- [x] 搜索结果高亮
- [x] 搜索结果导航（n / N 跳转）
- [x] 按发送者筛选（Ctrl+S）
- [x] 按时间/类型筛选（date_from/date_to/msg_type 参数）

### 5.2 聊天记录导出 ✅
- [x] JSON 导出（完整数据）
- [x] HTML 导出（类微信网页版样式）
- [x] CSV 导出（表格格式）
- [x] 按会话/时间范围/联系人导出（date_from/date_to 参数）
- [x] TUI 命令：`/export json` / `/export html` / `/export csv`
- [x] 会话信息/统计

### 5.3 消息发送状态 ✅
- [x] 发送中 `⏳` → 已发送 `✓` → 失败 `⚠`
- [x] 发送失败自动重试
- [x] 手动重发

---

## Phase 6: 自动化功能 ✅

### 6.1 自动回复 ✅
- [x] 规则引擎（关键词/前缀/精确/正则匹配）
- [x] 支持回复类型：文本/图片/文件（reply_type 字段）
- [x] 延迟回复（模拟人工）
- [x] TUI 管理命令：`/autoreply list/add/enable/disable/delete`

### 6.2 防撤回 ✅
- [x] 监听撤回事件，保存原始消息
- [x] 可配置开关
- [x] TUI 显示撤回标记

### 6.3 桌面通知 ✅
- [x] Linux: `notify-send` / `libnotify`
- [x] macOS: `terminal-notifier` / NSUserNotification
- [x] 免打扰时段
- [x] 按联系人/群组配置（notification_settings 表 + API）

---

## Phase 7: TUI 体验优化 ✅

### 7.1 主题系统增强 ✅
- [x] 内置多主题（Dark/Light/Solarized/Nord）
- [x] 自定义主题配置文件（TOML `[custom_theme]` 支持 #RGB 颜色）
- [x] 运行时切换

### 7.2 快捷键系统 ✅
- [x] 可自定义快捷键配置（TOML `[keybindings]` 映射）
- [x] Vim 模式支持（可选，`/vim` 命令 + `vim_mode` 配置）
- [x] 快捷键解析器（`key_matches()` 支持 `ctrl+r` 等组合键）

### 7.3 性能优化 ✅
- [x] 消息虚拟滚动（大会话）
- [x] 消息懒加载 + 增量渲染
- [x] 内存占用优化（仅加载可视区域消息）

### 7.4 输入体验 ✅
- [x] 草稿保存（切换会话自动保存/恢复）
- [x] 输入法兼容优化（KeyEventKind::Press 过滤 + BracketedPaste + 键盘增强协议）
- [x] 多行输入支持
- [x] 置顶/静音
- [x] 消息日期分隔符

---

## Phase 8: 多账号支持 ✅

### 8.1 多账号管理 ✅
- [x] 多个独立会话（每个账号独立 Bot 实例 + AccountContext）
- [x] 账号切换快捷键（`Ctrl+1`~`Ctrl+5`）
- [x] `/account` 命令
- [x] 账号列表 API

### 8.2 多账号 UI ✅
- [x] 账号指示器（顶部状态栏 `[1/2]` 多账号显示）
- [x] 账号切换器面板（`/accounts` 命令弹出面板）

---

## Phase 9: Web 界面（后续扩展） 📋

**前期不实现，仅预留架构。**

### 9.1 HTTP/WebSocket API 📋
- [ ] REST API（复用 Daemon 业务逻辑）
- [ ] WebSocket 实时消息推送
- [ ] JWT 认证

### 9.2 Web 前端 📋
- [ ] SvelteKit 前端
- [ ] 响应式设计
- [ ] PWA 支持

---

## 开发优先级排序

### 短期（1-2 周）✅ 已完成
1. Phase 2: 完整消息类型支持（补全 openwechat 所有消息类型）
2. Phase 4.1-4.2: 热登录 + 免扫码登录（提升开发体验）
3. Phase 2.4: 防撤回功能

### 中期（2-4 周）✅ 已完成
4. Phase 3: 联系人与群组管理
5. Phase 5: 搜索增强 + 导出
6. Phase 4.4: 自动重连
7. Phase 6: 自动回复

### 长期（1-2 月）✅ 已完成（除 Web 界面外）
8. Phase 7: TUI 体验优化
9. Phase 8: 多账号支持
10. Phase 9: Web 界面 → 📋 仅预留架构

---

## 当前已完成统计

| Phase | 完成度 |
|-------|--------|
| Phase 0: 基础框架 | ✅ 100% |
| Phase 1: 消息核心 | ✅ 100% |
| Phase 2: 完整消息类型 | ✅ 100% |
| Phase 3: 联系人群组 | ✅ 100% |
| Phase 4: 登录增强 | ✅ 100% |
| Phase 5: 搜索与数据 | ✅ 100% |
| Phase 6: 自动化 | ✅ 100% |
| Phase 7: TUI 优化 | ✅ 100% |
| Phase 8: 多账号 | ✅ 100% |
| Phase 9: Web 界面 | 📋 架构预留 |
