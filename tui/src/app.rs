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
    pub created_at: String,
}

pub struct App {
    pub running: bool,
    pub view_mode: ViewMode,
    pub input_mode: InputMode,
    pub show_help: bool,

    pub account_id: Option<String>,
    pub account_status: String,

    pub conversations: Vec<Conversation>,
    pub selected_conversation: usize,

    pub current_conversation_id: Option<String>,
    pub current_conversation_name: String,
    pub messages: Vec<Message>,
    pub message_scroll: usize,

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
            show_help: false,
            account_id: None,
            account_status: "offline".to_string(),
            conversations: Vec::new(),
            selected_conversation: 0,
            current_conversation_id: None,
            current_conversation_name: String::new(),
            messages: Vec::new(),
            message_scroll: 0,
            input: String::new(),
            cursor_position: 0,
            status_message: "启动中...".to_string(),
            connected: false,
            need_load_conversations: false,
        }
    }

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
        self.view_mode = ViewMode::Chat;
        self.input_mode = InputMode::Normal;
    }

    pub fn close_chat(&mut self) {
        self.view_mode = ViewMode::Conversations;
        self.input_mode = InputMode::Normal;
        self.input.clear();
        self.cursor_position = 0;
    }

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

    pub fn scroll_messages_up(&mut self) {
        self.message_scroll = self.message_scroll.saturating_add(3);
    }

    pub fn scroll_messages_down(&mut self) {
        self.message_scroll = self.message_scroll.saturating_sub(3);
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
