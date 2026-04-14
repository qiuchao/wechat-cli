use chrono::Datelike;
use serde::Deserialize;
use std::collections::HashSet;
use unicode_width::UnicodeWidthStr;

/// message_scroll 的"底部对齐"哨兵值（足够大，渲染时 clamp 到实际最大）
pub const MSG_SCROLL_BOTTOM: usize = usize::MAX / 2;

#[derive(Debug, Clone, PartialEq)]
pub enum ViewMode {
    Conversations,
    Chat,
    /// 好友列表
    Contacts,
    /// 搜索模式（会话内 or 全局）
    Search,
    /// 转发会话选择器
    ForwardPicker,
    /// 好友请求列表
    FriendRequests,
    /// 自动回复规则管理
    AutoReply,
}

/// 好友面板焦点
#[derive(Debug, Clone, PartialEq)]
pub enum ContactFocus {
    List,
    Detail,
}

/// @提及成员选择器状态
#[derive(Debug, Clone, PartialEq)]
pub enum MentionState {
    /// 未激活
    Inactive,
    /// 正在选择成员（过滤词）
    Selecting(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum InputMode {
    Normal,
    Editing,
    /// 命令输入（/ 前缀）
    Command,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FocusPane {
    ConversationList,
    MessageList,
    InputBox,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MessageAction {
    None,
    Menu(usize),
}

/// 消息发送状态
#[derive(Debug, Clone, PartialEq)]
pub enum SendStatus {
    Sending,
    Sent,
    Failed,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Conversation {
    pub id: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default, rename = "type")]
    pub conv_type: String,
    #[serde(default)]
    pub last_message: String,
    #[serde(default)]
    pub last_message_at: String,
    #[serde(default)]
    pub unread_count: i64,
    #[serde(default)]
    pub draft: String,
    #[serde(default)]
    pub is_pinned: bool,
    #[serde(default)]
    pub is_muted: bool,
    /// 最后一条消息的发送者名（群聊显示用）
    #[serde(default)]
    pub last_sender_name: String,
    /// 最后一条消息是否来自自己
    #[serde(default)]
    pub last_is_from_self: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct FriendRequest {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub from_id: String,
    #[serde(default)]
    pub from_name: String,
    #[serde(default)]
    pub hello_msg: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct AutoReplyRule {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub pattern: String,
    #[serde(default)]
    pub reply: String,
    #[serde(default)]
    pub match_type: String,
    #[serde(default)]
    pub enabled: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct GroupMember {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub nickname: String,
    #[serde(default)]
    pub remark_name: String,
}

#[derive(Debug, Clone, Default)]
pub struct ConvInfo {
    pub total: i64,
    pub from_self: i64,
    pub from_others: i64,
    pub first_at: String,
    pub last_at: String,
    pub sender_count: i64,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct Contact {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub nickname: String,
    #[serde(default)]
    pub remark_name: String,
    #[serde(default)]
    pub avatar_url: String,
    #[serde(rename = "type", default)]
    pub contact_type: String,
    #[serde(default)]
    pub signature: String,
    /// 性别：0=未知 1=男 2=女
    #[serde(default)]
    pub sex: i64,
    #[serde(default)]
    pub province: String,
    #[serde(default)]
    pub city: String,
    #[serde(default)]
    pub country: String,
    /// 是否星标好友
    #[serde(default)]
    pub star: bool,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Message {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub conversation_id: String,
    #[serde(default)]
    pub sender_id: String,
    #[serde(default)]
    pub sender_name: String,
    #[serde(default)]
    pub msg_type: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub is_from_self: bool,
    #[serde(default)]
    pub is_revoked: bool,
    /// 防撤回保存的原始内容
    #[serde(default)]
    pub original_content: String,
    #[serde(default)]
    pub created_at: String,
    /// 引用的消息 ID (0 表示没有引用)
    #[serde(default)]
    pub reply_to_id: i64,
    /// 引用的消息内容快照（daemon 可能直接返回，否则由 TUI 查找）
    #[serde(default)]
    pub reply_to_content: String,
    /// 引用消息的发送者名
    #[serde(default)]
    pub reply_to_sender: String,
    /// 附加数据 (JSON string from daemon, includes is_at etc.)
    #[serde(default)]
    pub extra_data: String,
    /// 是否 @了自己
    #[serde(default)]
    pub is_at: bool,
    /// 仅本地状态，不从服务端反序列化
    #[serde(skip)]
    pub send_status: Option<SendStatus>,
}

impl Message {
    /// Check if this message is an @mention, from either the direct field or extra_data JSON.
    pub fn is_at_me(&self) -> bool {
        if self.is_at {
            return true;
        }
        if !self.extra_data.is_empty() {
            if let Ok(map) = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&self.extra_data) {
                if let Some(v) = map.get("is_at") {
                    return v == "true" || v == true;
                }
            }
        }
        false
    }
}

pub struct App {
    pub running: bool,
    pub view_mode: ViewMode,
    pub input_mode: InputMode,
    pub focus_pane: FocusPane,
    pub show_help: bool,

    pub account_id: Option<String>,
    pub account_status: String,

    pub conversations: Vec<Conversation>,
    pub selected_conversation: usize,
    /// 会话列表非置顶区域的行级滚动偏移，由渲染层读写
    pub conv_non_pinned_scroll: std::cell::Cell<usize>,

    pub current_conversation_id: Option<String>,
    pub current_conversation_name: String,
    pub messages: Vec<Message>,
    /// 消息列表行级滚动偏移（从顶部算，0 = 显示最开头）
    pub message_scroll: usize,
    /// 每帧由渲染层写入：消息面板实际可用行数（精确值）
    pub msg_viewport_height: std::cell::Cell<usize>,
    /// 每帧由渲染层写入：每条消息占用的行数（用于 ensure_selected_visible）
    pub msg_line_heights: Vec<usize>,
    /// 每帧由渲染层写入：消息列表实际渲染的总行数
    pub msg_total_lines: std::cell::Cell<usize>,
    /// 每帧由渲染层写入：每条消息在 all_lines 中的起始行号（精确值）
    pub msg_start_lines: std::cell::Cell<Vec<usize>>,
    /// 打开会话时记录的未读数，用于在消息列表里插入未读分割线
    pub unread_marker_count: i64,
    /// 未读分割线对应的消息索引（该索引及之后的消息是未读的）
    pub unread_marker_index: Option<usize>,
    /// 消息加载后等待首帧渲染完毕再滚动到第一条未读消息
    pub scroll_to_unread_pending: bool,

    pub selected_message: Option<usize>,
    pub message_action: MessageAction,

    pub reply_to: Option<Message>,

    /// 多行输入内容（Vec 的每个元素是一行）
    pub input_lines: Vec<String>,
    /// 当前光标所在行
    pub input_row: usize,
    /// 当前光标在该行的字符位置
    pub cursor_position: usize,
    /// 输入框垂直滚动偏移（超出最大高度时用）
    pub input_scroll: usize,
    /// 输入框最大显示行数（超出后滚动）
    pub input_max_lines: usize,
    /// 渲染层写回：输入框实际可显示的内容行数（含顶部提示行修正）
    pub input_viewport_h: std::cell::Cell<usize>,

    /// 命令输入内容（/ 后面的字符串）
    pub command_input: String,
    /// 当前命令建议列表选中索引（None = 无选中）
    pub command_suggestion_idx: Option<usize>,

    /// 当前高亮的搜索词（跳转后保留用于高亮）
    pub highlight_query: String,
    /// 搜索查询词
    pub search_query: String,
    /// 消息搜索结果
    pub search_results: Vec<Message>,
    /// 联系人/会话搜索结果（在会话列表中模糊匹配名称）
    pub search_conv_results: Vec<Conversation>,
    /// 搜索结果选中索引（联系人结果在前，消息结果在后）
    pub search_selected: usize,
    /// 搜索模式：true = 会话内，false = 全局
    pub search_in_conversation: bool,
    /// 搜索按发送者过滤
    pub search_sender_filter: String,

    /// 转发选择器：选中的会话索引
    pub forward_selected: usize,
    /// 待转发的消息（单条转发）
    pub forward_message: Option<Message>,
    /// 多选消息：选中的消息索引集合（用于批量转发）
    pub multi_selected: std::collections::HashSet<usize>,
    /// 是否处于多选模式
    pub multi_select_mode: bool,
    /// 待批量转发的消息列表
    pub forward_messages: Vec<Message>,

    /// 好友列表
    pub contacts: Vec<Contact>,
    /// 好友列表选中索引
    pub contact_selected: usize,
    /// 好友面板焦点
    pub contact_focus: ContactFocus,
    /// 好友列表过滤词（/ 输入）
    pub contact_filter: String,
    /// 过滤后的好友索引列表
    pub contact_filtered: Vec<usize>,
    /// 备注编辑状态（Some = 正在编辑备注，值为输入内容）
    pub editing_remark: Option<String>,

    /// 是否还有更多历史消息可加载
    pub has_more_messages: bool,
    /// 正在加载更多消息中
    pub loading_more: bool,

    /// @提及成员选择器
    pub mention_state: MentionState,
    /// 当前会话的群成员列表（id, 显示名）
    pub group_members: Vec<(String, String)>,
    /// @选择器过滤后的成员索引
    pub mention_filtered: Vec<usize>,
    /// @选择器当前选中索引
    pub mention_selected: usize,

    /// 桌面通知开关
    pub notifications_enabled: bool,

    /// 好友请求列表
    pub friend_requests: Vec<FriendRequest>,
    /// 好友请求选中索引
    pub friend_request_selected: usize,
    /// 待处理请求数（badge）
    pub pending_friend_requests: usize,

    /// 自动回复规则
    pub auto_reply_rules: Vec<AutoReplyRule>,
    /// 自动回复选中索引
    pub auto_reply_selected: usize,

    pub status_message: String,
    pub connected: bool,
    pub need_load_conversations: bool,
    /// 是否需要刷新好友请求
    pub need_load_friend_requests: bool,
    /// 断线重连尝试次数
    pub reconnect_attempts: u32,
    /// 待切换主题（由 /theme 命令设置）
    pub pending_theme: Option<String>,

    /// 会话列表分类过滤：0=全部(不含公众号) 1=私聊+群 2=公众号
    pub conv_filter: u8,
    /// 联系人分类过滤：""=全部 "friend"=好友 "group"=群 "official"=公众号
    pub contact_type_filter: String,
    /// 群成员完整列表（群详情视图）
    pub group_member_list: Vec<GroupMember>,
    /// 群成员列表滚动偏移
    pub group_member_scroll: usize,
    /// 是否正在查看群成员列表
    pub show_group_members: bool,
    /// 当前会话统计信息
    pub conv_info: Option<ConvInfo>,
    /// 免打扰设置
    pub dnd_enabled: bool,
    pub dnd_start: String,
    pub dnd_end: String,
    /// 二维码文本（Unicode 字符画），显示于登录面板
    pub qrcode_text: Option<String>,
    /// 二维码状态："waiting" 等待扫码 / "scanned" 已扫码待确认 / "confirmed" 已确认登录中
    pub qrcode_status: String,
    /// 当前活跃账号索引（多账号）
    pub active_account_index: usize,
    /// 所有已登录的账号列表 (id, nickname, status)
    pub account_list: Vec<(String, String, String)>,
    /// 是否启用 Vim 模式
    pub vim_mode: bool,
    /// 自定义快捷键映射
    pub keybindings: std::collections::HashMap<String, String>,
    /// 是否显示账号切换面板
    pub show_account_panel: bool,
    /// 在当前会话中隐藏的会话 id 集合（仅显示层面，不删数据）
    pub hidden_convs: HashSet<String>,
}

impl App {
    pub fn new() -> Self {
        Self {
            running: true,
            view_mode: ViewMode::Conversations,
            input_mode: InputMode::Normal,
            focus_pane: FocusPane::ConversationList,
            show_help: false,
            account_id: None,
            account_status: "offline".to_string(),
            conversations: Vec::new(),
            selected_conversation: 0,
            conv_non_pinned_scroll: std::cell::Cell::new(0),
            current_conversation_id: None,
            current_conversation_name: String::new(),
            messages: Vec::new(),
            message_scroll: MSG_SCROLL_BOTTOM,
            msg_viewport_height: std::cell::Cell::new(20),
            msg_line_heights: Vec::new(),
            msg_total_lines: std::cell::Cell::new(0),
            msg_start_lines: std::cell::Cell::new(Vec::new()),
            unread_marker_count: 0,
            unread_marker_index: None,
            scroll_to_unread_pending: false,
            selected_message: None,
            message_action: MessageAction::None,
            reply_to: None,
            input_lines: vec![String::new()],
            input_row: 0,
            cursor_position: 0,
            input_scroll: 0,
            input_max_lines: 20,
            input_viewport_h: std::cell::Cell::new(20),
            command_input: String::new(),
            command_suggestion_idx: None,
            highlight_query: String::new(),
            search_query: String::new(),
            search_results: Vec::new(),
            search_conv_results: Vec::new(),
            search_selected: 0,
            search_in_conversation: false,
            search_sender_filter: String::new(),
            forward_selected: 0,
            forward_message: None,
            multi_selected: std::collections::HashSet::new(),
            multi_select_mode: false,
            forward_messages: Vec::new(),
            has_more_messages: false,
            loading_more: false,
            mention_state: MentionState::Inactive,
            group_members: Vec::new(),
            mention_filtered: Vec::new(),
            mention_selected: 0,
            notifications_enabled: true,
            friend_requests: Vec::new(),
            friend_request_selected: 0,
            pending_friend_requests: 0,
            auto_reply_rules: Vec::new(),
            auto_reply_selected: 0,
            need_load_friend_requests: false,
            reconnect_attempts: 0,
            pending_theme: None,
            contacts: Vec::new(),
            contact_selected: 0,
            contact_focus: ContactFocus::List,
            contact_filter: String::new(),
            contact_filtered: Vec::new(),
            editing_remark: None,
            conv_filter: 0,
            contact_type_filter: String::new(),
            group_member_list: Vec::new(),
            group_member_scroll: 0,
            show_group_members: false,
            conv_info: None,
            dnd_enabled: false,
            dnd_start: "23:00".to_string(),
            dnd_end: "07:00".to_string(),
            qrcode_text: None,
            qrcode_status: "waiting".to_string(),
            active_account_index: 0,
            account_list: Vec::new(),
            vim_mode: false,
            keybindings: std::collections::HashMap::new(),
            show_account_panel: false,
            hidden_convs: HashSet::new(),
            status_message: "启动中...".to_string(),
            connected: false,
            need_load_conversations: false,
        }
    }

    // ─── 焦点切换 ────────────────────────────────────────────────────────────

    /// 保底：确保当前 focus_pane 对当前 view_mode 是合法的，否则重置到默认值
    pub fn ensure_valid_focus(&mut self) {
        let valid = match self.view_mode {
            ViewMode::Chat => matches!(
                self.focus_pane,
                FocusPane::ConversationList | FocusPane::MessageList | FocusPane::InputBox
            ),
            ViewMode::Conversations => self.focus_pane == FocusPane::ConversationList,
            // 其他全屏模式不依赖 focus_pane
            _ => true,
        };
        if !valid {
            self.focus_pane = match self.view_mode {
                ViewMode::Chat => FocusPane::ConversationList,
                _ => FocusPane::ConversationList,
            };
            self.input_mode = InputMode::Normal;
        }
    }

    pub fn select_last_message(&mut self) {
        if !self.messages.is_empty() {
            self.selected_message = Some(self.messages.len() - 1);
            self.ensure_selected_visible();
        } else {
            self.selected_message = None;
        }
    }

    pub fn cycle_focus_forward(&mut self) {
        if self.view_mode != ViewMode::Chat {
            return;
        }
        self.message_action = MessageAction::None;
        self.focus_pane = match self.focus_pane {
            FocusPane::ConversationList => {
                self.select_last_message();
                self.input_mode = InputMode::Normal;
                FocusPane::MessageList
            }
            FocusPane::MessageList => {
                self.input_mode = InputMode::Editing;
                FocusPane::InputBox
            }
            FocusPane::InputBox => {
                self.input_mode = InputMode::Normal;
                FocusPane::ConversationList
            }
        };
    }

    pub fn cycle_focus_backward(&mut self) {
        if self.view_mode != ViewMode::Chat {
            return;
        }
        self.message_action = MessageAction::None;
        self.focus_pane = match self.focus_pane {
            FocusPane::ConversationList => {
                self.input_mode = InputMode::Editing;
                FocusPane::InputBox
            }
            FocusPane::MessageList => {
                self.input_mode = InputMode::Normal;
                FocusPane::ConversationList
            }
            FocusPane::InputBox => {
                self.input_mode = InputMode::Normal;
                self.select_last_message();
                FocusPane::MessageList
            }
        };
    }

    // ─── 会话导航 ─────────────────────────────────────────────────────────────

    pub fn move_conversation_up(&mut self) {
        if self.selected_conversation > 0 {
            self.selected_conversation -= 1;
        }
    }

    pub fn move_conversation_down(&mut self) {
        if !self.conversations.is_empty()
            && self.selected_conversation < self.conversations.len() - 1
        {
            self.selected_conversation += 1;
        }
    }

    pub fn move_conversation_page_up(&mut self, page: usize) {
        self.selected_conversation = self.selected_conversation.saturating_sub(page);
    }

    pub fn move_conversation_page_down(&mut self, page: usize) {
        if !self.conversations.is_empty() {
            self.selected_conversation = (self.selected_conversation + page)
                .min(self.conversations.len() - 1);
        }
    }

    pub fn open_conversation(&mut self) {
        if self.conversations.is_empty() {
            return;
        }
        let conv = &self.conversations[self.selected_conversation];
        self.current_conversation_id = Some(conv.id.clone());
        self.current_conversation_name = conv.display_name.clone();
        self.messages.clear();
        self.message_scroll = 0;
        // 记录打开时的未读数，等消息加载完后计算分割线位置
        self.unread_marker_count = conv.unread_count;
        self.unread_marker_index = None;
        self.selected_message = None;
        self.message_action = MessageAction::None;
        self.reply_to = None;
        self.multi_select_mode = false;
        self.multi_selected.clear();
        self.message_scroll = MSG_SCROLL_BOTTOM;
        self.has_more_messages = false;
        self.loading_more = false;
        self.highlight_query.clear();
        // 恢复草稿
        let draft = conv.draft.clone();
        self.input_lines = if draft.is_empty() {
            vec![String::new()]
        } else {
            draft.lines().map(String::from).collect()
        };
        self.input_row = self.input_lines.len().saturating_sub(1);
        self.cursor_position = self.current_line().chars().count();
        self.input_scroll = 0;
        self.scroll_input_to_cursor();
        self.view_mode = ViewMode::Chat;
        self.input_mode = InputMode::Normal;
        self.focus_pane = FocusPane::MessageList;
    }

    pub fn close_chat(&mut self) {
        self.view_mode = ViewMode::Conversations;
        self.input_mode = InputMode::Normal;
        self.focus_pane = FocusPane::ConversationList;
        self.message_action = MessageAction::None;
        self.selected_message = None;
        self.reply_to = None;
        self.input_lines = vec![String::new()];
        self.input_row = 0;
        self.cursor_position = 0;
    }

    // ─── 消息导航 ─────────────────────────────────────────────────────────────

    fn is_selectable_msg(msg: &Message) -> bool {
        !matches!(msg.msg_type.as_str(), "system" | "tickle")
    }

    pub fn move_message_up(&mut self) {
        if self.messages.is_empty() {
            return;
        }
        let start = match self.selected_message {
            None => self.messages.len(),
            Some(i) => i,
        };
        let mut idx = start;
        loop {
            if idx == 0 {
                break;
            }
            idx -= 1;
            if Self::is_selectable_msg(&self.messages[idx]) {
                self.selected_message = Some(idx);
                break;
            }
        }
        self.message_action = MessageAction::None;
        self.ensure_selected_visible();
    }

    pub fn move_message_down(&mut self) {
        if self.messages.is_empty() {
            return;
        }
        let start = match self.selected_message {
            None => {
                let mut found = None;
                for i in (0..self.messages.len()).rev() {
                    if Self::is_selectable_msg(&self.messages[i]) {
                        found = Some(i);
                        break;
                    }
                }
                self.selected_message = found;
                self.message_action = MessageAction::None;
                self.ensure_selected_visible();
                return;
            }
            Some(i) => i,
        };
        for idx in (start + 1)..self.messages.len() {
            if Self::is_selectable_msg(&self.messages[idx]) {
                self.selected_message = Some(idx);
                break;
            }
        }
        self.message_action = MessageAction::None;
        self.ensure_selected_visible();
    }

    /// 确保当前选中的消息在视口内，必要时调整 message_scroll
    pub fn ensure_selected_visible(&mut self) {
        let Some(sel_idx) = self.selected_message else { return };
        let vh = self.msg_viewport_height.get().max(3);
        let total = self.msg_total_lines.get();

        // 使用渲染层写回的精确起始行号表
        let start_lines = self.msg_start_lines.take();
        if start_lines.len() <= sel_idx {
            self.msg_start_lines.set(start_lines);
            return;
        }

        let sel_start = start_lines[sel_idx];
        // 下一条消息的起始行就是当前消息的结束行；最后一条用 total
        let sel_end = if sel_idx + 1 < start_lines.len() {
            start_lines[sel_idx + 1]
        } else {
            total
        };
        self.msg_start_lines.set(start_lines);

        if sel_end == sel_start {
            return; // 空消息，跳过
        }

        let view_top = self.message_scroll;
        let view_bot = self.message_scroll + vh;

        if sel_start < view_top {
            // 消息在视口上方，滚到消息顶部
            self.message_scroll = sel_start;
        } else if sel_end > view_bot {
            // 消息在视口下方，滚动使消息底部刚好可见
            self.message_scroll = sel_end.saturating_sub(vh);
        }
        // 限制不超过底部
        if total > vh {
            let max_scroll = total - vh;
            if self.message_scroll > max_scroll {
                self.message_scroll = max_scroll;
            }
        }
    }

    pub fn deselect_message(&mut self) {
        self.selected_message = None;
        self.message_action = MessageAction::None;
        // 多选模式下 Esc 先退出多选，再取消选中
        if self.multi_select_mode {
            self.cancel_multi_select();
        }
    }

    // ─── 消息操作菜单 ─────────────────────────────────────────────────────────

    pub fn open_message_menu(&mut self) {
        if let Some(idx) = self.selected_message {
            if let Some(msg) = self.messages.get(idx) {
                // 系统消息和拍一拍不支持操作菜单
                if matches!(msg.msg_type.as_str(), "system" | "tickle") {
                    return;
                }
            }
            self.message_action = MessageAction::Menu(0);
        }
    }

    pub fn menu_items(&self) -> Vec<&'static str> {
        if let Some(idx) = self.selected_message {
            if let Some(msg) = self.messages.get(idx) {
                if matches!(msg.msg_type.as_str(), "system" | "tickle") {
                    return vec![];
                }
                let has_link = msg.msg_type == "article" && {
                    serde_json::from_str::<serde_json::Value>(&msg.extra_data)
                        .ok()
                        .and_then(|v| v.get("article_url").and_then(|u| u.as_str()).map(|s| !s.is_empty()))
                        .unwrap_or(false)
                };
                // 只有文本和文章类型支持转发
                let can_forward = matches!(msg.msg_type.as_str(), "text" | "article");
                if msg.is_from_self && !msg.is_revoked {
                    if has_link && can_forward {
                        return vec!["复制文本", "复制链接", "打开链接", "引用回复", "转发消息", "撤回消息"];
                    }
                    if can_forward {
                        return vec!["复制文本", "引用回复", "转发消息", "撤回消息"];
                    }
                    return vec!["复制文本", "引用回复", "撤回消息"];
                }
                if has_link && can_forward {
                    return vec!["复制文本", "复制链接", "打开链接", "引用回复", "转发消息"];
                }
                if can_forward {
                    return vec!["复制文本", "引用回复", "转发消息"];
                }
                return vec!["复制文本", "引用回复"];
            }
        }
        vec!["复制文本", "引用回复", "转发消息"]
    }

    pub fn menu_up(&mut self) {
        if let MessageAction::Menu(i) = &self.message_action {
            let len = self.menu_items().len();
            let new_i = if *i > 0 { i - 1 } else { len - 1 };
            self.message_action = MessageAction::Menu(new_i);
        }
    }

    pub fn menu_down(&mut self) {
        if let MessageAction::Menu(i) = &self.message_action {
            let len = self.menu_items().len();
            self.message_action = MessageAction::Menu((i + 1) % len);
        }
    }

    pub fn menu_selection(&self) -> Option<usize> {
        match &self.message_action {
            MessageAction::Menu(i) => Some(*i),
            _ => None,
        }
    }

    pub fn close_menu(&mut self) {
        self.message_action = MessageAction::None;
    }

    // ─── 引用回复 ─────────────────────────────────────────────────────────────

    pub fn start_reply(&mut self) {
        if let Some(idx) = self.selected_message {
            if let Some(msg) = self.messages.get(idx) {
                self.reply_to = Some(msg.clone());
            }
        }
        self.message_action = MessageAction::None;
        self.focus_pane = FocusPane::MessageList;
        self.input_mode = InputMode::Editing;
    }

    pub fn cancel_reply(&mut self) {
        self.reply_to = None;
    }

    // ─── 转发 ─────────────────────────────────────────────────────────────────

    pub fn start_forward(&mut self) {
        if let Some(idx) = self.selected_message {
            if let Some(msg) = self.messages.get(idx) {
                self.forward_message = Some(msg.clone());
                self.forward_messages.clear(); // 确保不混入旧的批量选择
                self.forward_selected = self.selected_conversation;
                self.message_action = MessageAction::None;
                self.view_mode = ViewMode::ForwardPicker;
            }
        }
    }

    pub fn forward_up(&mut self) {
        if self.forward_selected > 0 {
            self.forward_selected -= 1;
        }
    }

    pub fn forward_down(&mut self) {
        if !self.conversations.is_empty()
            && self.forward_selected < self.conversations.len() - 1
        {
            self.forward_selected += 1;
        }
    }

    pub fn cancel_forward(&mut self) {
        self.forward_message = None;
        self.forward_messages.clear();
        self.view_mode = ViewMode::Chat;
        self.focus_pane = FocusPane::MessageList;
    }

    // ─── 多选模式 ─────────────────────────────────────────────────────────────

    /// 切换当前选中消息的多选状态
    pub fn toggle_multi_select(&mut self) {
        if let Some(idx) = self.selected_message {
            if let Some(msg) = self.messages.get(idx) {
                if matches!(msg.msg_type.as_str(), "system" | "tickle") {
                    return;
                }
            }
            if self.multi_selected.contains(&idx) {
                self.multi_selected.remove(&idx);
                if self.multi_selected.is_empty() {
                    self.multi_select_mode = false;
                }
            } else {
                self.multi_selected.insert(idx);
                self.multi_select_mode = true;
            }
        }
    }

    /// 退出多选模式，清空选集
    pub fn cancel_multi_select(&mut self) {
        self.multi_select_mode = false;
        self.multi_selected.clear();
    }

    /// 启动多选转发：收集所有已选消息（按时间顺序），进入转发选择器
    pub fn start_multi_forward(&mut self) {
        if self.multi_selected.is_empty() {
            return;
        }
        let mut indices: Vec<usize> = self.multi_selected.iter().copied().collect();
        indices.sort_unstable();
        self.forward_messages = indices
            .iter()
            .filter_map(|&i| self.messages.get(i).cloned())
            .filter(|m| !m.content.is_empty())
            .collect();
        if self.forward_messages.is_empty() {
            return;
        }
        self.forward_message = None;
        self.forward_selected = self.selected_conversation;
        self.message_action = MessageAction::None;
        self.multi_select_mode = false;
        self.multi_selected.clear();
        self.view_mode = ViewMode::ForwardPicker;
    }

    // ─── 搜索 ─────────────────────────────────────────────────────────────────

    pub fn open_search(&mut self, in_conversation: bool) {
        self.search_query.clear();
        self.search_results.clear();
        self.search_conv_results.clear();
        self.search_selected = 0;
        self.search_in_conversation = in_conversation;
        self.search_sender_filter.clear();
        self.view_mode = ViewMode::Search;
    }

    /// 联系人+消息搜索结果总数
    pub fn search_total(&self) -> usize {
        self.search_conv_results.len() + self.search_results.len()
    }

    pub fn search_up(&mut self) {
        if self.search_selected > 0 {
            self.search_selected -= 1;
        }
    }

    pub fn search_down(&mut self) {
        let total = self.search_total();
        if total > 0 && self.search_selected + 1 < total {
            self.search_selected += 1;
        }
    }

    pub fn close_search(&mut self) {
        self.search_results.clear();
        self.search_conv_results.clear();
        self.search_query.clear();
        self.view_mode = if self.current_conversation_id.is_some() {
            ViewMode::Chat
        } else {
            ViewMode::Conversations
        };
        self.ensure_valid_focus();
    }

    // ─── 命令系统 ─────────────────────────────────────────────────────────────

    pub fn start_command(&mut self) {
        self.command_input.clear();
        self.command_suggestion_idx = None;
        self.input_mode = InputMode::Command;
    }

    pub fn command_push(&mut self, c: char) {
        self.command_input.push(c);
        self.command_suggestion_idx = None; // 输入变化时重置选中
    }

    pub fn command_pop(&mut self) {
        self.command_input.pop();
        self.command_suggestion_idx = None;
    }

    pub fn get_command(&self) -> String {
        self.command_input.trim().to_string()
    }

    pub fn cancel_command(&mut self) {
        self.command_input.clear();
        self.command_suggestion_idx = None;
        self.input_mode = InputMode::Normal;
    }

    /// 所有可用命令：(命令名, 参数提示, 描述)
    pub fn all_commands() -> &'static [(&'static str, &'static str, &'static str)] {
        &[
            ("theme",     "<dark|light|solarized|nord>", "切换主题"),
            ("search",    "[关键词]",                     "全局搜索消息/联系人"),
            ("contacts",  "[friend|group|official|sync]", "打开联系人列表；sync 从微信重拉并清理"),
            ("info",      "",                             "查看当前会话统计"),
            ("members",   "",                             "查看群成员列表"),
            ("requests",  "",                             "好友请求列表"),
            ("notify",    "<on|off>",                     "开关桌面通知"),
            ("dnd",       "[on|off|HH:MM-HH:MM]",        "免打扰设置"),
            ("autoreply", "[list|add|del]",               "自动回复规则"),
            ("account",   "[list|add|switch]",            "账号管理"),
            ("export",    "[json|html|csv]",              "导出聊天记录"),
            ("sendimg",   "<图片路径>",                    "发送图片"),
            ("sendfile",  "<文件路径>",                    "发送文件"),
            ("login",     "[账号名]",                     "登录微信（弹出二维码）"),
            ("sendvideo", "<视频路径>",                    "发送视频"),
            ("invite",    "<好友ID>",                     "邀请好友进当前群"),
            ("file",      "[消息]",                       "发送到文件传输助手"),
            ("batch",     "<内容>",                       "批量群发当前文本到多个会话"),
            ("notify",    "on|off|default",               "设置当前会话通知模式"),
            ("accounts",  "",                             "显示账号切换面板"),
            ("vim",       "on|off",                       "切换 Vim 模式"),
            ("clear",     "",                             "清空输入"),
            ("help",      "",                             "显示帮助"),
            ("logout",    "",                             "登出当前账号"),
            ("delete",    "",                             "删除当前会话及全部聊天记录（不可恢复）"),
        ]
    }

    /// 根据当前输入过滤命令建议（只匹配第一个词，即命令名部分）
    pub fn command_suggestions(&self) -> Vec<(&'static str, &'static str, &'static str)> {
        // 只取输入的第一个词来匹配命令名
        let query = self.command_input
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_lowercase();
        if query.is_empty() {
            return Self::all_commands().to_vec();
        }
        Self::all_commands()
            .iter()
            .filter(|(name, _, _)| name.starts_with(query.as_str()))
            .copied()
            .collect()
    }

    /// 在建议列表中向上导航
    pub fn command_suggestion_up(&mut self) {
        let suggestions = self.command_suggestions();
        if suggestions.is_empty() { return; }
        self.command_suggestion_idx = Some(match self.command_suggestion_idx {
            None | Some(0) => suggestions.len() - 1,
            Some(i) => i - 1,
        });
    }

    /// 在建议列表中向下导航
    pub fn command_suggestion_down(&mut self) {
        let suggestions = self.command_suggestions();
        if suggestions.is_empty() { return; }
        self.command_suggestion_idx = Some(match self.command_suggestion_idx {
            None => 0,
            Some(i) => (i + 1) % suggestions.len(),
        });
    }

    /// 用选中的建议补全命令名（保留已有参数部分）
    pub fn apply_command_suggestion(&mut self) {
        let suggestions = self.command_suggestions();
        let idx = match self.command_suggestion_idx {
            Some(i) if i < suggestions.len() => i,
            _ => return,
        };
        let (name, _, _) = suggestions[idx];
        // 保留命令名之后的参数
        let rest = self.command_input
            .find(' ')
            .map(|p| self.command_input[p..].to_string())
            .unwrap_or_default();
        self.command_input = format!("{}{}", name, rest);
        self.command_suggestion_idx = None;
    }

    // ─── 多行输入 ─────────────────────────────────────────────────────────────

    pub fn current_line(&self) -> &str {
        self.input_lines
            .get(self.input_row)
            .map(|s| s.as_str())
            .unwrap_or("")
    }

    fn current_line_mut(&mut self) -> &mut String {
        if self.input_row >= self.input_lines.len() {
            self.input_lines.push(String::new());
        }
        &mut self.input_lines[self.input_row]
    }

    fn byte_index(&self) -> usize {
        self.current_line()
            .char_indices()
            .nth(self.cursor_position)
            .map(|(i, _)| i)
            .unwrap_or(self.current_line().len())
    }

    pub fn insert_char(&mut self, c: char) {
        let idx = self.byte_index();
        self.current_line_mut().insert(idx, c);
        self.cursor_position += 1;
    }

    /// Shift+Enter / Enter：在当前位置换行
    pub fn insert_newline(&mut self) {
        let idx = self.byte_index();
        let rest = self.input_lines[self.input_row].split_off(idx);
        self.input_row += 1;
        self.input_lines.insert(self.input_row, rest);
        self.cursor_position = 0;
        self.scroll_input_to_cursor();
    }

    /// 插入一段可能包含换行的文本（用于粘贴）
    pub fn insert_str(&mut self, s: &str) {
        // 统一处理 \r\n、\r、\n 三种换行符
        let normalized = s.replace("\r\n", "\n").replace('\r', "\n");
        for (i, part) in normalized.split('\n').enumerate() {
            if i > 0 {
                self.insert_newline();
            }
            if part.is_empty() {
                continue;
            }
            let byte_idx = self.byte_index();
            self.input_lines[self.input_row].insert_str(byte_idx, part);
            self.cursor_position += part.chars().count();
        }
        self.scroll_input_to_cursor();
    }

    pub fn delete_char(&mut self) {
        if self.cursor_position > 0 {
            let current_byte = self.byte_index();
            self.cursor_position -= 1;
            let prev_byte = self.byte_index();
            self.input_lines[self.input_row].drain(prev_byte..current_byte);
        } else if self.input_row > 0 {
            // 合并到上一行
            let current = self.input_lines.remove(self.input_row);
            self.input_row -= 1;
            let prev_len = self.input_lines[self.input_row].chars().count();
            self.input_lines[self.input_row].push_str(&current);
            self.cursor_position = prev_len;
            self.scroll_input_to_cursor();
        }
    }

    pub fn delete_char_forward(&mut self) {
        let line_len = self.current_line().chars().count();
        if self.cursor_position < line_len {
            let current = self.byte_index();
            let next = self.input_lines[self.input_row][current..]
                .char_indices()
                .nth(1)
                .map(|(i, _)| current + i)
                .unwrap_or(self.input_lines[self.input_row].len());
            self.input_lines[self.input_row].drain(current..next);
        } else if self.input_row + 1 < self.input_lines.len() {
            let next_line = self.input_lines.remove(self.input_row + 1);
            self.input_lines[self.input_row].push_str(&next_line);
        }
    }

    pub fn move_cursor_left(&mut self) {
        if self.cursor_position > 0 {
            self.cursor_position -= 1;
        } else if self.input_row > 0 {
            self.input_row -= 1;
            self.cursor_position = self.current_line().chars().count();
            self.scroll_input_to_cursor();
        }
    }

    pub fn move_cursor_right(&mut self) {
        let line_len = self.current_line().chars().count();
        if self.cursor_position < line_len {
            self.cursor_position += 1;
        } else if self.input_row + 1 < self.input_lines.len() {
            self.input_row += 1;
            self.cursor_position = 0;
            self.scroll_input_to_cursor();
        }
    }

    pub fn cursor_home(&mut self) {
        self.cursor_position = 0;
    }

    pub fn cursor_end(&mut self) {
        self.cursor_position = self.current_line().chars().count();
    }

    /// 上移一行（多行输入内行间移动）
    pub fn move_input_row_up(&mut self) {
        if self.input_row > 0 {
            self.input_row -= 1;
            let new_len = self.input_lines[self.input_row].chars().count();
            self.cursor_position = self.cursor_position.min(new_len);
            self.scroll_input_to_cursor();
        }
    }

    /// 下移一行（多行输入内行间移动）
    pub fn move_input_row_down(&mut self) {
        if self.input_row + 1 < self.input_lines.len() {
            self.input_row += 1;
            let new_len = self.input_lines[self.input_row].chars().count();
            self.cursor_position = self.cursor_position.min(new_len);
            self.scroll_input_to_cursor();
        }
    }

    pub fn clear_input(&mut self) {
        self.input_lines = vec![String::new()];
        self.input_row = 0;
        self.cursor_position = 0;
        self.input_scroll = 0;
    }

    /// 获取完整输入内容并清空
    pub fn get_input_and_clear(&mut self) -> String {
        let text = self.input_lines.join("\n");
        self.clear_input();
        text
    }

    /// 当前输入是否为空
    pub fn input_is_empty(&self) -> bool {
        self.input_lines.iter().all(|l| l.is_empty())
    }

    /// 输入框总行数
    pub fn input_line_count(&self) -> usize {
        self.input_lines.len()
    }

    /// 根据当前 input_row 调整 input_scroll，使光标始终可见
    pub fn scroll_input_to_cursor(&mut self) {
        // 优先使用渲染层写回的实际视口高度，否则退回 input_max_lines
        let vh = {
            let v = self.input_viewport_h.get();
            if v > 0 { v } else { self.input_max_lines }
        };
        if self.input_row < self.input_scroll {
            self.input_scroll = self.input_row;
        } else if self.input_row >= self.input_scroll + vh {
            self.input_scroll = self.input_row + 1 - vh;
        }
    }

    pub fn visual_cursor_position(&self) -> usize {
        let before: String = self
            .current_line()
            .chars()
            .take(self.cursor_position)
            .collect();
        UnicodeWidthStr::width(before.as_str())
    }

    // ─── 滚动 ─────────────────────────────────────────────────────────────────

    pub fn scroll_messages_up(&mut self) {
        let vh = self.msg_viewport_height.get().max(3);
        let step = vh.saturating_sub(2).max(3);
        let total = {
            let t = self.msg_total_lines.get();
            if t > 0 { t } else {
                self.msg_line_heights.iter().sum::<usize>().max(self.messages.len() * 3)
            }
        };
        let current = if self.message_scroll >= MSG_SCROLL_BOTTOM {
            total.saturating_sub(vh)
        } else {
            self.message_scroll
        };
        self.message_scroll = current.saturating_sub(step);
        self.selected_message = None;
        self.message_action = MessageAction::None;
    }

    pub fn scroll_messages_down(&mut self) {
        let vh = self.msg_viewport_height.get().max(3);
        let step = vh.saturating_sub(2).max(3);
        if self.message_scroll >= MSG_SCROLL_BOTTOM {
            return;
        }
        let new_scroll = self.message_scroll.saturating_add(step);
        let total = {
            let t = self.msg_total_lines.get();
            if t > 0 { t } else {
                self.msg_line_heights.iter().sum::<usize>().max(self.messages.len() * 3)
            }
        };
        let max_scroll = total.saturating_sub(vh);
        if new_scroll >= max_scroll {
            self.message_scroll = MSG_SCROLL_BOTTOM;
        } else {
            self.message_scroll = new_scroll;
        }
        self.selected_message = None;
        self.message_action = MessageAction::None;
    }

    /// 在绘制前调用：仅更新每条消息行高估算（视口高度由渲染层精确写入）
    pub fn update_msg_layout(&mut self, _term_height: u16, _input_height: u16) {

        // 估算每条消息行高：系统消息 2 行，普通消息 3 行（头+内容+空行）
        self.msg_line_heights = self.messages.iter().map(|m| {
            if matches!(m.msg_type.as_str(), "system" | "tickle") {
                2
            } else {
                3
            }
        }).collect();
    }

    // ─── 事件处理 ─────────────────────────────────────────────────────────────

    pub fn handle_new_message(&mut self, msg: Message) {
        if let Some(ref current_id) = self.current_conversation_id {
            if msg.conversation_id == *current_id {
                // 记录推送前的末尾索引
                let prev_last = self.messages.len().saturating_sub(1);
                self.messages.push(msg);
                let new_last = self.messages.len() - 1;

                // 如果当前在底部跟随模式（scroll 哨兵），或 selected_message 已经是上一条末尾，
                // 则自动把选中光标推进到最新消息
                let at_bottom = self.message_scroll >= MSG_SCROLL_BOTTOM;
                let was_at_last = self.selected_message == Some(prev_last);
                if self.selected_message.is_some() && (at_bottom || was_at_last) {
                    self.selected_message = Some(new_last);
                    // 保持底部对齐
                    self.message_scroll = MSG_SCROLL_BOTTOM;
                }
            }
        }
    }

    pub fn handle_conversation_updated(&mut self, conv: Conversation) {
        // 判断是否是当前正在查看的会话（含焦点在会话列表但聊天已打开的场景）
        let is_current = self.view_mode == ViewMode::Chat
            && self.current_conversation_id.as_deref() == Some(conv.id.as_str());

        if let Some(pos) = self.conversations.iter().position(|c| c.id == conv.id) {
            let existing = &mut self.conversations[pos];
            // 保留本地已有的 display_name，防止 daemon 推送空名字时覆盖
            let name = if conv.display_name.is_empty() {
                existing.display_name.clone()
            } else {
                conv.display_name.clone()
            };
            // is_pinned：事件现从 DB 带出，以服务端为准（含手机端取消置顶）
            let is_pinned = conv.is_pinned;
            // is_muted：事件未必携带，沿用「任一为 true 则静音」
            let is_muted  = existing.is_muted  || conv.is_muted;
            let conv_type = if conv.conv_type.is_empty() {
                existing.conv_type.clone()
            } else {
                conv.conv_type.clone()
            };
            let draft = existing.draft.clone();
            *existing = conv;
            existing.display_name = name;
            existing.is_pinned = is_pinned;
            existing.is_muted  = is_muted;
            existing.conv_type = conv_type;
            existing.draft = draft;
            if is_current {
                existing.unread_count = 0;
            }
        } else {
            self.conversations.push(conv);
        }

        // sort_conversations 内部使用 current_conversation_id 作为锚点恢复 selected_conversation
        self.sort_conversations();
    }

    // ─── 好友面板 ─────────────────────────────────────────────────────────────

    pub fn open_contacts(&mut self) {
        self.view_mode = ViewMode::Contacts;
        self.contact_focus = ContactFocus::List;
        self.contact_filter.clear();
        self.rebuild_contact_filter();
        if !self.contact_filtered.is_empty() {
            self.contact_selected = 0;
        }
    }

    pub fn close_contacts(&mut self) {
        self.contact_filter.clear();
        self.view_mode = if self.current_conversation_id.is_some() {
            ViewMode::Chat
        } else {
            ViewMode::Conversations
        };
        self.ensure_valid_focus();
    }

    pub fn rebuild_contact_filter(&mut self) {
        let q = self.contact_filter.to_lowercase();
        self.contact_filtered = self
            .contacts
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                if q.is_empty() {
                    return true;
                }
                c.nickname.to_lowercase().contains(&q)
                    || c.remark_name.to_lowercase().contains(&q)
                    || c.username.to_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect();
        // 保持选中在范围内
        if self.contact_selected >= self.contact_filtered.len() {
            self.contact_selected = 0;
        }
    }

    pub fn contact_filter_push(&mut self, c: char) {
        self.contact_filter.push(c);
        self.rebuild_contact_filter();
    }

    pub fn contact_filter_pop(&mut self) {
        self.contact_filter.pop();
        self.rebuild_contact_filter();
    }

    pub fn contact_move_up(&mut self) {
        if self.contact_selected > 0 {
            self.contact_selected -= 1;
        }
    }

    pub fn contact_move_down(&mut self) {
        if !self.contact_filtered.is_empty()
            && self.contact_selected < self.contact_filtered.len() - 1
        {
            self.contact_selected += 1;
        }
    }

    /// 当前选中的好友（经过过滤映射）
    pub fn selected_contact(&self) -> Option<&Contact> {
        self.contact_filtered
            .get(self.contact_selected)
            .and_then(|&i| self.contacts.get(i))
    }

    // ─── @提及选择器 ──────────────────────────────────────────────────────────

    pub fn open_mention(&mut self) {
        self.mention_state = MentionState::Selecting(String::new());
        self.rebuild_mention_filter();
        self.mention_selected = 0;
    }

    pub fn close_mention(&mut self) {
        self.mention_state = MentionState::Inactive;
        self.mention_filtered.clear();
    }

    pub fn mention_filter(&self) -> &str {
        match &self.mention_state {
            MentionState::Selecting(s) => s.as_str(),
            _ => "",
        }
    }

    pub fn mention_filter_push(&mut self, c: char) {
        if let MentionState::Selecting(ref mut s) = self.mention_state {
            s.push(c);
        }
        self.rebuild_mention_filter();
        self.mention_selected = 0;
    }

    pub fn mention_filter_pop(&mut self) {
        if let MentionState::Selecting(ref mut s) = self.mention_state {
            s.pop();
        }
        self.rebuild_mention_filter();
    }

    pub fn rebuild_mention_filter(&mut self) {
        let q = self.mention_filter().to_lowercase();
        self.mention_filtered = self
            .group_members
            .iter()
            .enumerate()
            .filter(|(_, (_, name))| q.is_empty() || name.to_lowercase().contains(&q))
            .map(|(i, _)| i)
            .collect();
        if self.mention_selected >= self.mention_filtered.len() {
            self.mention_selected = 0;
        }
    }

    pub fn mention_up(&mut self) {
        if self.mention_selected > 0 {
            self.mention_selected -= 1;
        }
    }

    pub fn mention_down(&mut self) {
        if !self.mention_filtered.is_empty()
            && self.mention_selected < self.mention_filtered.len() - 1
        {
            self.mention_selected += 1;
        }
    }

    /// 选中当前 @ 成员，插入到输入中，返回插入的文本
    pub fn confirm_mention(&mut self) -> Option<String> {
        let idx = *self.mention_filtered.get(self.mention_selected)?;
        let (_, name) = self.group_members.get(idx)?.clone();
        // 删掉输入框里 @ 后面已打的过滤词
        let filter_len = self.mention_filter().chars().count();
        for _ in 0..filter_len {
            self.delete_char();
        }
        // 删掉 @ 符号本身
        self.delete_char();
        let insert = format!("@{} ", name);
        for c in insert.chars() {
            self.insert_char(c);
        }
        self.close_mention();
        Some(insert)
    }

    /// 判断是否为群聊
    pub fn is_group_chat(&self) -> bool {
        self.conversations
            .get(self.selected_conversation)
            .map(|c| c.conv_type == "group")
            .unwrap_or(false)
    }

    // ─── 好友请求 ─────────────────────────────────────────────────────────────

    pub fn open_friend_requests(&mut self) {
        self.view_mode = ViewMode::FriendRequests;
        self.friend_request_selected = 0;
    }

    pub fn close_friend_requests(&mut self) {
        self.view_mode = if self.current_conversation_id.is_some() {
            ViewMode::Chat
        } else {
            ViewMode::Conversations
        };
        self.ensure_valid_focus();
    }

    pub fn friend_request_up(&mut self) {
        if self.friend_request_selected > 0 {
            self.friend_request_selected -= 1;
        }
    }

    pub fn friend_request_down(&mut self) {
        if !self.friend_requests.is_empty()
            && self.friend_request_selected < self.friend_requests.len() - 1
        {
            self.friend_request_selected += 1;
        }
    }

    pub fn selected_friend_request(&self) -> Option<&FriendRequest> {
        self.friend_requests.get(self.friend_request_selected)
    }

    pub fn update_pending_count(&mut self) {
        self.pending_friend_requests = self.friend_requests
            .iter()
            .filter(|r| r.status == "pending")
            .count();
    }

    // ─── 自动回复 ─────────────────────────────────────────────────────────────

    pub fn open_auto_reply(&mut self) {
        self.view_mode = ViewMode::AutoReply;
        self.auto_reply_selected = 0;
    }

    pub fn close_auto_reply(&mut self) {
        self.view_mode = if self.current_conversation_id.is_some() {
            ViewMode::Chat
        } else {
            ViewMode::Conversations
        };
        self.ensure_valid_focus();
    }

    pub fn auto_reply_up(&mut self) {
        if self.auto_reply_selected > 0 {
            self.auto_reply_selected -= 1;
        }
    }

    pub fn auto_reply_down(&mut self) {
        if !self.auto_reply_rules.is_empty()
            && self.auto_reply_selected < self.auto_reply_rules.len() - 1
        {
            self.auto_reply_selected += 1;
        }
    }

    // ─── 置顶 / 静音 ──────────────────────────────────────────────────────────

    pub fn toggle_pin_current(&mut self) -> Option<(String, bool)> {
        let conv = self.conversations.get_mut(self.selected_conversation)?;
        conv.is_pinned = !conv.is_pinned;
        let pinned = conv.is_pinned;
        let id = conv.id.clone();
        self.sort_conversations();
        // 保持选中位置
        if let Some(pos) = self.conversations.iter().position(|c| c.id == id) {
            self.selected_conversation = pos;
        }
        Some((id, pinned))
    }

    pub fn toggle_mute_current(&mut self) -> Option<(String, bool)> {
        let conv = self.conversations.get_mut(self.selected_conversation)?;
        conv.is_muted = !conv.is_muted;
        Some((conv.id.clone(), conv.is_muted))
    }

    /// 隐藏当前会话（仅从列表中移除，不删除消息），返回被隐藏的会话 id
    pub fn hide_current_conv(&mut self) -> Option<String> {
        let conv = self.conversations.get(self.selected_conversation)?;
        let id = conv.id.clone();
        self.hidden_convs.insert(id.clone());
        // 移动选中到过滤后的下一个可见项
        let indices = self.filtered_conv_indices();
        self.selected_conversation = indices.first().copied().unwrap_or(0);
        Some(id)
    }

    /// 判断某会话是否符合当前 conv_filter
    pub fn conv_matches_filter(&self, conv: &Conversation) -> bool {
        // 已被用户手动隐藏
        if self.hidden_convs.contains(&conv.id) {
            return false;
        }
        // last_message 为空且无未读消息，过滤掉（回显空消息产生的脏数据）
        // 置顶会话始终保留，避免列表里「置顶」整块消失
        if conv.last_message.trim().is_empty() && conv.unread_count == 0 && !conv.is_pinned {
            return false;
        }
        match self.conv_filter {
            0 => conv.conv_type != "official", // 默认：隐藏公众号
            1 => conv.conv_type != "official", // 私聊+群（同上）
            2 => conv.conv_type == "official", // 仅公众号
            _ => true,
        }
    }

    /// 过滤后的会话索引列表（全局 conversations 的下标）
    pub fn filtered_conv_indices(&self) -> Vec<usize> {
        self.conversations
            .iter()
            .enumerate()
            .filter(|(_, c)| self.conv_matches_filter(c))
            .map(|(i, _)| i)
            .collect()
    }

    /// 当前 selected_conversation（全局下标）在过滤视图中的位置；
    /// 若不在过滤结果中，查找最近的过滤位置（避免跳到第一个）
    pub fn selected_conv_filtered_pos(&self) -> Option<usize> {
        let indices = self.filtered_conv_indices();
        if indices.is_empty() {
            return None;
        }
        if let Some(pos) = indices.iter().position(|&i| i == self.selected_conversation) {
            return Some(pos);
        }
        // 优先用 current_conversation_id 查找（更可靠）
        if let Some(ref cid) = self.current_conversation_id {
            if let Some(global) = self.conversations.iter().position(|c| c.id == *cid) {
                if let Some(pos) = indices.iter().position(|&i| i == global) {
                    return Some(pos);
                }
            }
        }
        // 都找不到时，返回离 selected_conversation 最近的过滤位置
        let sel = self.selected_conversation;
        let closest = indices.iter().enumerate().min_by_key(|(_, &i)| {
            (i as isize - sel as isize).unsigned_abs()
        });
        closest.map(|(pos, _)| pos)
    }

    /// 在过滤视图中向下移动（selected_conversation 保持为全局下标）
    pub fn move_conv_filtered_down(&mut self) {
        let indices = self.filtered_conv_indices();
        if indices.is_empty() { return; }
        let cur_pos = indices.iter().position(|&i| i == self.selected_conversation)
            .unwrap_or(0);
        if cur_pos + 1 < indices.len() {
            self.selected_conversation = indices[cur_pos + 1];
        }
    }

    /// 在过滤视图中向上移动（selected_conversation 保持为全局下标）
    pub fn move_conv_filtered_up(&mut self) {
        let indices = self.filtered_conv_indices();
        if indices.is_empty() { return; }
        let cur_pos = indices.iter().position(|&i| i == self.selected_conversation)
            .unwrap_or(0);
        if cur_pos > 0 {
            self.selected_conversation = indices[cur_pos - 1];
        }
    }

    /// 在过滤视图中跳到下一个有未读数的会话（先向下再从头循环，不含当前项）
    /// 返回是否切换到了其它会话
    pub fn move_conv_filtered_next_unread(&mut self) -> bool {
        let indices = self.filtered_conv_indices();
        if indices.is_empty() {
            return false;
        }
        let cur_pos = indices
            .iter()
            .position(|&i| i == self.selected_conversation)
            .unwrap_or(0);
        let has_unread = |gi: usize| self.conversations[gi].unread_count > 0;
        for pos in (cur_pos + 1)..indices.len() {
            let gi = indices[pos];
            if has_unread(gi) {
                self.selected_conversation = gi;
                return true;
            }
        }
        for pos in 0..cur_pos {
            let gi = indices[pos];
            if has_unread(gi) {
                self.selected_conversation = gi;
                return true;
            }
        }
        false
    }

    /// 切换会话过滤器，并把 selected_conversation 重置到过滤结果的第一项
    pub fn set_conv_filter(&mut self, filter: u8) {
        self.conv_filter = filter;
        let indices = {
            // 临时用新 filter 算一次
            let old = self.conv_filter;
            self.conv_filter = filter;
            let r = self.filtered_conv_indices();
            self.conv_filter = old;
            r
        };
        self.conv_filter = filter;
        self.selected_conversation = indices.first().copied().unwrap_or(0);
    }

    /// 用 contacts 里正确的 type 修正 conversations 的 type（弥补 daemon 存储 bug）
    /// 仅按会话 id 与联系人 id 精确匹配，避免「昵称与公众号同名」把私聊误标成公众号从而在默认 Tab 里被整行过滤掉。
    pub fn fix_conv_types_from_contacts(&mut self) {
        for conv in &mut self.conversations {
            if matches!(conv.conv_type.as_str(), "private" | "friend" | "") {
                if let Some(contact) = self.contacts.iter().find(|c| c.id == conv.id) {
                    if !contact.contact_type.is_empty() && contact.contact_type != "private" {
                        conv.conv_type = contact.contact_type.clone();
                    }
                }
            }
        }
    }

    /// 确保 selected_conversation 与 current_conversation_id 同步（Chat 模式下）
    pub fn sync_selected_to_current(&mut self) {
        if let Some(ref cid) = self.current_conversation_id {
            if self.conversations.get(self.selected_conversation)
                .map(|c| c.id != *cid)
                .unwrap_or(true)
            {
                if let Some(pos) = self.conversations.iter().position(|c| c.id == *cid) {
                    self.selected_conversation = pos;
                }
            }
        }
    }

    pub fn sort_conversations(&mut self) {
        // 优先用 current_conversation_id 作为锚点（更可靠），回退到 selected_conversation
        let anchor_id = self.current_conversation_id.clone()
            .or_else(|| self.conversations.get(self.selected_conversation).map(|c| c.id.clone()));

        self.conversations.sort_by(|a, b| {
            // 置顶优先
            match (a.is_pinned, b.is_pinned) {
                (true, false) => std::cmp::Ordering::Less,
                (false, true) => std::cmp::Ordering::Greater,
                _ => b.last_message_at.cmp(&a.last_message_at),
            }
        });

        if let Some(id) = anchor_id {
            if let Some(pos) = self.conversations.iter().position(|c| c.id == id) {
                self.selected_conversation = pos;
            }
        }
    }
}

pub fn format_time(s: &str) -> String {
    if s.is_empty() {
        return String::new();
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
        return dt.format("%H:%M").to_string();
    }
    let trimmed = s.split('.').next().unwrap_or(s);
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S") {
        return dt.format("%H:%M").to_string();
    }
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S") {
        return dt.format("%H:%M").to_string();
    }
    if s.len() > 19 {
        if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(&s[..19], "%Y-%m-%d %H:%M:%S") {
            return dt.format("%H:%M").to_string();
        }
    }
    String::new()
}

/// 将 created_at 解析为 Unix 时间戳（秒），解析失败返回 0
pub fn parse_timestamp_secs(s: &str) -> i64 {
    if s.is_empty() {
        return 0;
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
        return dt.timestamp();
    }
    let trimmed = s.split('.').next().unwrap_or(s);
    // 无时区的时间戳当作本地时间，直接取 NaiveDateTime 的秒数作相对差值比较即可
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S") {
        return dt.and_utc().timestamp();
    }
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S") {
        return dt.and_utc().timestamp();
    }
    0
}

/// 从 created_at 提取日期标签："今天"、"昨天"、"2025-01-15" 等
pub fn format_date_label(s: &str) -> String {
    if s.is_empty() {
        return String::new();
    }
    let parse = |s: &str| -> Option<chrono::NaiveDate> {
        if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
            return Some(dt.date_naive());
        }
        let trimmed = s.split('.').next().unwrap_or(s);
        if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S") {
            return Some(dt.date());
        }
        if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S") {
            return Some(dt.date());
        }
        None
    };
    let Some(date) = parse(s) else {
        return String::new();
    };
    let today = chrono::Local::now().date_naive();
    if date == today {
        "今天".to_string()
    } else if date == today - chrono::Duration::days(1) {
        "昨天".to_string()
    } else if date.year() == today.year() {
        date.format("%m月%d日").to_string()
    } else {
        date.format("%Y-%m-%d").to_string()
    }
}

pub fn is_in_dnd(dnd_enabled: bool, dnd_start: &str, dnd_end: &str) -> bool {
    if !dnd_enabled {
        return false;
    }
    let now = chrono::Local::now().format("%H:%M").to_string();
    let now_s = now.as_str();
    if dnd_start <= dnd_end {
        now_s >= dnd_start && now_s < dnd_end
    } else {
        now_s >= dnd_start || now_s < dnd_end
    }
}
