use serde::Deserialize;
use unicode_width::UnicodeWidthStr;

#[derive(Debug, Clone, PartialEq)]
pub enum ViewMode {
    Conversations,
    Chat,
}

#[derive(Debug, Clone, PartialEq)]
pub enum InputMode {
    Normal,
    Editing,
}

/// 当前焦点面板
#[derive(Debug, Clone, PartialEq)]
pub enum FocusPane {
    ConversationList,
    MessageList,
}

/// 消息操作菜单状态
#[derive(Debug, Clone, PartialEq)]
pub enum MessageAction {
    None,
    /// 菜单展开，选中哪个选项
    Menu(usize),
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
    #[serde(default)]
    pub created_at: String,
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

    /// 消息列表中当前选中的索引（None = 没有选中）
    pub selected_message: Option<usize>,
    /// 当前消息操作菜单状态
    pub message_action: MessageAction,

    /// 引用回复的消息（写输入前设置）
    pub reply_to: Option<Message>,

    pub input: String,
    pub cursor_position: usize,

    pub status_message: String,
    pub connected: bool,
    pub need_load_conversations: bool,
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
            input: String::new(),
            cursor_position: 0,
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
        self.input.clear();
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

    /// 打开当前选中消息的操作菜单
    pub fn open_message_menu(&mut self) {
        if self.selected_message.is_some() {
            self.message_action = MessageAction::Menu(0);
        }
    }

    /// 获取菜单选项列表（根据是否是自己的消息动态决定）
    pub fn menu_items(&self) -> Vec<&'static str> {
        if let Some(idx) = self.selected_message {
            if let Some(msg) = self.messages.get(idx) {
                if msg.is_from_self && !msg.is_revoked {
                    return vec!["引用回复", "撤回消息"];
                }
            }
        }
        vec!["引用回复"]
    }

    pub fn menu_up(&mut self) {
        if let MessageAction::Menu(i) = &self.message_action {
            let len = self.menu_items().len();
            if *i > 0 {
                self.message_action = MessageAction::Menu(i - 1);
            } else {
                self.message_action = MessageAction::Menu(len - 1);
            }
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

    // ─── 滚动 ─────────────────────────────────────────────────────────────────

    pub fn scroll_messages_up(&mut self) {
        self.message_scroll = self.message_scroll.saturating_add(3);
    }

    pub fn scroll_messages_down(&mut self) {
        self.message_scroll = self.message_scroll.saturating_sub(3);
    }

    // ─── 输入框 ───────────────────────────────────────────────────────────────

    fn byte_index(&self) -> usize {
        self.input
            .char_indices()
            .nth(self.cursor_position)
            .map(|(i, _)| i)
            .unwrap_or(self.input.len())
    }

    pub fn insert_char(&mut self, c: char) {
        let idx = self.byte_index();
        self.input.insert(idx, c);
        self.cursor_position += 1;
    }

    pub fn delete_char(&mut self) {
        if self.cursor_position > 0 {
            let current = self.byte_index();
            self.cursor_position -= 1;
            let prev = self.byte_index();
            self.input.drain(prev..current);
        }
    }

    pub fn delete_char_forward(&mut self) {
        let char_count = self.input.chars().count();
        if self.cursor_position < char_count {
            let current = self.byte_index();
            let next = self.input[current..]
                .char_indices()
                .nth(1)
                .map(|(i, _)| current + i)
                .unwrap_or(self.input.len());
            self.input.drain(current..next);
        }
    }

    pub fn move_cursor_left(&mut self) {
        if self.cursor_position > 0 {
            self.cursor_position -= 1;
        }
    }

    pub fn move_cursor_right(&mut self) {
        let char_count = self.input.chars().count();
        if self.cursor_position < char_count {
            self.cursor_position += 1;
        }
    }

    pub fn cursor_home(&mut self) {
        self.cursor_position = 0;
    }

    pub fn cursor_end(&mut self) {
        self.cursor_position = self.input.chars().count();
    }

    pub fn clear_input(&mut self) {
        self.input.clear();
        self.cursor_position = 0;
    }

    pub fn get_input_and_clear(&mut self) -> String {
        let text = self.input.clone();
        self.input.clear();
        self.cursor_position = 0;
        text
    }

    pub fn visual_cursor_position(&self) -> usize {
        let before: String = self.input.chars().take(self.cursor_position).collect();
        UnicodeWidthStr::width(before.as_str())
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

    pub fn sort_conversations(&mut self) {
        self.conversations
            .sort_by(|a, b| b.last_message_at.cmp(&a.last_message_at));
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
