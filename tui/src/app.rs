use chrono::Datelike;
use serde::Deserialize;
use unicode_width::UnicodeWidthStr;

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
    /// 仅本地状态，不从服务端反序列化
    #[serde(skip)]
    pub send_status: Option<SendStatus>,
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

    pub current_conversation_id: Option<String>,
    pub current_conversation_name: String,
    pub messages: Vec<Message>,
    pub message_scroll: usize,

    pub selected_message: Option<usize>,
    pub message_action: MessageAction,

    pub reply_to: Option<Message>,

    /// 多行输入内容（Vec 的每个元素是一行）
    pub input_lines: Vec<String>,
    /// 当前光标所在行
    pub input_row: usize,
    /// 当前光标在该行的字符位置
    pub cursor_position: usize,

    /// 命令输入内容（/ 后面的字符串）
    pub command_input: String,

    /// 当前高亮的搜索词（跳转后保留用于高亮）
    pub highlight_query: String,
    /// 搜索查询词
    pub search_query: String,
    /// 搜索结果
    pub search_results: Vec<Message>,
    /// 搜索结果选中索引
    pub search_selected: usize,
    /// 搜索模式：true = 会话内，false = 全局
    pub search_in_conversation: bool,
    /// 搜索按发送者过滤
    pub search_sender_filter: String,

    /// 转发选择器：选中的会话索引
    pub forward_selected: usize,
    /// 待转发的消息
    pub forward_message: Option<Message>,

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
    /// 当前活跃账号索引（多账号）
    pub active_account_index: usize,
    /// 所有已登录的账号列表 (id, nickname, status)
    pub account_list: Vec<(String, String, String)>,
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
            current_conversation_id: None,
            current_conversation_name: String::new(),
            messages: Vec::new(),
            message_scroll: 0,
            selected_message: None,
            message_action: MessageAction::None,
            reply_to: None,
            input_lines: vec![String::new()],
            input_row: 0,
            cursor_position: 0,
            command_input: String::new(),
            highlight_query: String::new(),
            search_query: String::new(),
            search_results: Vec::new(),
            search_selected: 0,
            search_in_conversation: false,
            search_sender_filter: String::new(),
            forward_selected: 0,
            forward_message: None,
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
            contact_type_filter: String::new(),
            group_member_list: Vec::new(),
            group_member_scroll: 0,
            show_group_members: false,
            conv_info: None,
            dnd_enabled: false,
            dnd_start: "23:00".to_string(),
            dnd_end: "07:00".to_string(),
            qrcode_text: None,
            active_account_index: 0,
            account_list: Vec::new(),
            status_message: "启动中...".to_string(),
            connected: false,
            need_load_conversations: false,
        }
    }

    // ─── 焦点切换 ────────────────────────────────────────────────────────────

    pub fn cycle_focus_forward(&mut self) {
        if self.view_mode != ViewMode::Chat {
            return;
        }
        self.focus_pane = match self.focus_pane {
            FocusPane::ConversationList => FocusPane::MessageList,
            FocusPane::MessageList => FocusPane::ConversationList,
        };
        self.message_action = MessageAction::None;
        self.input_mode = InputMode::Normal;
    }

    pub fn cycle_focus_backward(&mut self) {
        self.cycle_focus_forward();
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

    pub fn open_conversation(&mut self) {
        if self.conversations.is_empty() {
            return;
        }
        let conv = &self.conversations[self.selected_conversation];
        self.current_conversation_id = Some(conv.id.clone());
        self.current_conversation_name = conv.display_name.clone();
        self.messages.clear();
        self.message_scroll = 0;
        self.selected_message = None;
        self.message_action = MessageAction::None;
        self.reply_to = None;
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

    pub fn move_message_up(&mut self) {
        if self.messages.is_empty() {
            return;
        }
        match self.selected_message {
            None => {
                self.selected_message = Some(self.messages.len() - 1);
            }
            Some(i) if i > 0 => {
                self.selected_message = Some(i - 1);
            }
            _ => {}
        }
        self.message_action = MessageAction::None;
    }

    pub fn move_message_down(&mut self) {
        if self.messages.is_empty() {
            return;
        }
        match self.selected_message {
            None => {
                self.selected_message = Some(self.messages.len() - 1);
            }
            Some(i) if i + 1 < self.messages.len() => {
                self.selected_message = Some(i + 1);
            }
            _ => {}
        }
        self.message_action = MessageAction::None;
    }

    pub fn deselect_message(&mut self) {
        self.selected_message = None;
        self.message_action = MessageAction::None;
    }

    // ─── 消息操作菜单 ─────────────────────────────────────────────────────────

    pub fn open_message_menu(&mut self) {
        if self.selected_message.is_some() {
            self.message_action = MessageAction::Menu(0);
        }
    }

    pub fn menu_items(&self) -> Vec<&'static str> {
        if let Some(idx) = self.selected_message {
            if let Some(msg) = self.messages.get(idx) {
                if msg.is_from_self && !msg.is_revoked {
                    return vec!["引用回复", "转发消息", "撤回消息"];
                }
                return vec!["引用回复", "转发消息"];
            }
        }
        vec!["引用回复", "转发消息"]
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
        self.view_mode = ViewMode::Chat;
    }

    // ─── 搜索 ─────────────────────────────────────────────────────────────────

    pub fn open_search(&mut self, in_conversation: bool) {
        self.search_query.clear();
        self.search_results.clear();
        self.search_selected = 0;
        self.search_in_conversation = in_conversation;
        self.search_sender_filter.clear();
        self.view_mode = ViewMode::Search;
    }

    pub fn search_up(&mut self) {
        if self.search_selected > 0 {
            self.search_selected -= 1;
        }
    }

    pub fn search_down(&mut self) {
        if !self.search_results.is_empty()
            && self.search_selected < self.search_results.len() - 1
        {
            self.search_selected += 1;
        }
    }

    pub fn close_search(&mut self) {
        self.search_results.clear();
        self.search_query.clear();
        self.view_mode = if self.current_conversation_id.is_some() {
            ViewMode::Chat
        } else {
            ViewMode::Conversations
        };
    }

    // ─── 命令系统 ─────────────────────────────────────────────────────────────

    pub fn start_command(&mut self) {
        self.command_input.clear();
        self.input_mode = InputMode::Command;
    }

    pub fn command_push(&mut self, c: char) {
        self.command_input.push(c);
    }

    pub fn command_pop(&mut self) {
        self.command_input.pop();
    }

    pub fn get_command(&self) -> String {
        self.command_input.trim().to_string()
    }

    pub fn cancel_command(&mut self) {
        self.command_input.clear();
        self.input_mode = InputMode::Normal;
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

    /// Shift+Enter：在当前位置换行
    pub fn insert_newline(&mut self) {
        let idx = self.byte_index();
        let rest = self.input_lines[self.input_row].split_off(idx);
        self.input_row += 1;
        self.input_lines.insert(self.input_row, rest);
        self.cursor_position = 0;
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
        }
    }

    pub fn move_cursor_right(&mut self) {
        let line_len = self.current_line().chars().count();
        if self.cursor_position < line_len {
            self.cursor_position += 1;
        } else if self.input_row + 1 < self.input_lines.len() {
            self.input_row += 1;
            self.cursor_position = 0;
        }
    }

    pub fn cursor_home(&mut self) {
        self.cursor_position = 0;
    }

    pub fn cursor_end(&mut self) {
        self.cursor_position = self.current_line().chars().count();
    }

    pub fn clear_input(&mut self) {
        self.input_lines = vec![String::new()];
        self.input_row = 0;
        self.cursor_position = 0;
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
        self.message_scroll = self.message_scroll.saturating_add(3);
    }

    pub fn scroll_messages_down(&mut self) {
        self.message_scroll = self.message_scroll.saturating_sub(3);
    }

    // ─── 事件处理 ─────────────────────────────────────────────────────────────

    pub fn handle_new_message(&mut self, msg: Message) {
        if let Some(ref current_id) = self.current_conversation_id {
            if msg.conversation_id == *current_id {
                self.messages.push(msg);
            }
        }
    }

    pub fn handle_conversation_updated(&mut self, conv: Conversation) {
        let selected_id = self
            .conversations
            .get(self.selected_conversation)
            .map(|c| c.id.clone());

        if let Some(pos) = self.conversations.iter().position(|c| c.id == conv.id) {
            self.conversations[pos] = conv;
        } else {
            self.conversations.push(conv);
        }

        self.sort_conversations();

        if let Some(id) = selected_id {
            if let Some(pos) = self.conversations.iter().position(|c| c.id == id) {
                self.selected_conversation = pos;
            }
        }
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
        self.view_mode = ViewMode::Conversations;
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
        self.view_mode = ViewMode::Conversations;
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
        self.view_mode = ViewMode::Conversations;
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

    pub fn sort_conversations(&mut self) {
        let selected_id = self.conversations
            .get(self.selected_conversation)
            .map(|c| c.id.clone());

        self.conversations.sort_by(|a, b| {
            // 置顶优先
            match (a.is_pinned, b.is_pinned) {
                (true, false) => std::cmp::Ordering::Less,
                (false, true) => std::cmp::Ordering::Greater,
                _ => b.last_message_at.cmp(&a.last_message_at),
            }
        });

        if let Some(id) = selected_id {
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
