mod app;
mod config;
mod connection;
mod event;
mod theme;
mod ui;

use app::{App, Conversation, FocusPane, InputMode, Message, MessageAction, ViewMode};
use config::TuiConfig;
use connection::DaemonConnection;
use event::AppEvent;
use theme::Theme;

use crossterm::event::{KeyCode, KeyEventKind, KeyModifiers};
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use serde_json::json;
use std::io;
use tokio::sync::mpsc;

#[tokio::main]
async fn main() {
    setup_panic_hook();

    if let Err(e) = run().await {
        restore_terminal();
        eprintln!("错误: {}", e);
        std::process::exit(1);
    }

    restore_terminal();
}

fn setup_panic_hook() {
    let original = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_terminal();
        original(info);
    }));
}

fn restore_terminal() {
    let _ = disable_raw_mode();
    let _ = crossterm::execute!(io::stdout(), LeaveAlternateScreen);
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    enable_raw_mode()?;
    crossterm::execute!(io::stdout(), EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    let config = TuiConfig::default();
    let theme = Theme::dark();
    let mut app = App::new();

    let (event_tx, mut event_rx) = mpsc::unbounded_channel::<AppEvent>();

    let key_tx = event_tx.clone();
    std::thread::spawn(move || loop {
        if crossterm::event::poll(std::time::Duration::from_millis(50)).unwrap_or(false) {
            if let Ok(crossterm::event::Event::Key(key)) = crossterm::event::read() {
                if key_tx.send(AppEvent::Key(key)).is_err() {
                    break;
                }
            }
        }
    });

    let tick_tx = event_tx.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_millis(250));
        loop {
            interval.tick().await;
            if tick_tx.send(AppEvent::Tick).is_err() {
                break;
            }
        }
    });

    let conn = match DaemonConnection::connect(&config.daemon_host, config.daemon_port).await {
        Ok((c, daemon_event_rx)) => {
            app.connected = true;
            app.status_message = "已连接".to_string();

            let daemon_tx = event_tx.clone();
            tokio::spawn(async move {
                let mut rx = daemon_event_rx;
                while let Some((method, params)) = rx.recv().await {
                    if daemon_tx
                        .send(AppEvent::DaemonEvent(method, params))
                        .is_err()
                    {
                        break;
                    }
                }
                let _ = daemon_tx.send(AppEvent::DaemonEvent(
                    "_disconnected".to_string(),
                    json!({}),
                ));
            });

            Some(c)
        }
        Err(e) => {
            app.connected = false;
            app.status_message = format!("连接失败: {}", e);
            None
        }
    };

    if let Some(ref c) = conn {
        if c.send_request("ping", json!({})).await.is_ok() {
            app.status_message = "已连接到daemon".to_string();
        }

        if let Ok(result) = c.send_request("account.list", json!({})).await {
            if let Some(accounts) = result.get("accounts").and_then(|v| v.as_array()) {
                if let Some(acc) = accounts.first() {
                    app.account_id = acc.get("id").and_then(|v| v.as_str()).map(String::from);
                    app.account_status = acc
                        .get("status")
                        .and_then(|v| v.as_str())
                        .unwrap_or("unknown")
                        .to_string();
                }
            }
        }

        if app.account_id.is_none() {
            match c
                .send_request("account.login", json!({"name": "default"}))
                .await
            {
                Ok(result) => {
                    app.account_id = result
                        .get("account_id")
                        .and_then(|v| v.as_str())
                        .map(String::from);
                    app.status_message = "正在登录...".to_string();
                }
                Err(e) => {
                    app.status_message = format!("登录失败: {}", e);
                }
            }
        }

        if let Some(ref aid) = app.account_id {
            if let Ok(result) = c
                .send_request("conversation.list", json!({"account_id": aid}))
                .await
            {
                if let Some(convs) = result.get("conversations") {
                    if let Ok(list) = serde_json::from_value::<Vec<Conversation>>(convs.clone()) {
                        app.conversations = list;
                        app.sort_conversations();
                    }
                }
                if app.account_status == "online" {
                    app.status_message = "就绪".to_string();
                }
            }
        }
    }

    loop {
        terminal.draw(|f| ui::render(f, &app, &theme))?;

        let Some(event) = event_rx.recv().await else {
            break;
        };

        match event {
            AppEvent::Key(key) => {
                if key.kind != KeyEventKind::Press {
                    continue;
                }
                if key.code == KeyCode::Char('c')
                    && key.modifiers.contains(KeyModifiers::CONTROL)
                {
                    app.running = false;
                } else if app.show_help {
                    app.show_help = false;
                } else {
                    handle_key(&mut app, key.code, key.modifiers, conn.as_ref()).await;
                }
            }
            AppEvent::DaemonEvent(method, params) => {
                handle_daemon_event(&mut app, &method, params);
            }
            AppEvent::Tick => {
                if app.need_load_conversations {
                    app.need_load_conversations = false;
                    if let Some(ref c) = conn {
                        if let Some(ref aid) = app.account_id {
                            if let Ok(result) = c
                                .send_request("conversation.list", json!({"account_id": aid}))
                                .await
                            {
                                if let Some(convs) = result.get("conversations") {
                                    if let Ok(list) = serde_json::from_value::<Vec<Conversation>>(
                                        convs.clone(),
                                    ) {
                                        app.conversations = list;
                                        app.sort_conversations();
                                        app.status_message = "就绪".to_string();
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        if !app.running {
            break;
        }
    }

    Ok(())
}

async fn handle_key(
    app: &mut App,
    code: KeyCode,
    modifiers: KeyModifiers,
    conn: Option<&DaemonConnection>,
) {
    // Tab / Shift+Tab：在 Chat 模式下切换面板焦点
    if app.view_mode == ViewMode::Chat && app.input_mode == InputMode::Normal {
        if code == KeyCode::Tab {
            app.cycle_focus_forward();
            return;
        }
        if code == KeyCode::BackTab {
            app.cycle_focus_backward();
            return;
        }
    }

    match (&app.view_mode, &app.input_mode, &app.focus_pane) {
        // ── 会话列表焦点 ──────────────────────────────────────────────────────
        (ViewMode::Conversations, InputMode::Normal, _)
        | (ViewMode::Chat, InputMode::Normal, FocusPane::ConversationList) => match code {
            KeyCode::Char('q') if app.view_mode == ViewMode::Conversations => {
                app.running = false
            }
            KeyCode::Esc if app.view_mode == ViewMode::Chat => app.close_chat(),
            KeyCode::Char('j') | KeyCode::Down => app.move_conversation_down(),
            KeyCode::Char('k') | KeyCode::Up => app.move_conversation_up(),
            KeyCode::Char('?') => app.show_help = true,
            KeyCode::Enter => {
                app.open_conversation();
                load_messages(app, conn).await;
            }
            _ => {}
        },

        // ── 消息列表焦点（普通模式，无菜单）──────────────────────────────────
        (ViewMode::Chat, InputMode::Normal, FocusPane::MessageList)
            if app.message_action == MessageAction::None =>
        {
            match code {
                KeyCode::Esc | KeyCode::Char('q') => {
                    if app.selected_message.is_some() {
                        app.deselect_message();
                    } else {
                        app.close_chat();
                    }
                }
                KeyCode::Char('i') | KeyCode::Enter if app.selected_message.is_none() => {
                    app.input_mode = InputMode::Editing;
                }
                // 上下选消息
                KeyCode::Char('k') | KeyCode::Up => app.move_message_up(),
                KeyCode::Char('j') | KeyCode::Down => app.move_message_down(),
                // 页面滚动
                KeyCode::PageUp => app.scroll_messages_up(),
                KeyCode::PageDown => app.scroll_messages_down(),
                // 打开操作菜单
                KeyCode::Enter if app.selected_message.is_some() => app.open_message_menu(),
                KeyCode::Char('?') => app.show_help = true,
                _ => {}
            }
        }

        // ── 消息操作菜单 ──────────────────────────────────────────────────────
        (ViewMode::Chat, InputMode::Normal, FocusPane::MessageList) => match code {
            KeyCode::Esc | KeyCode::Char('q') => app.close_menu(),
            KeyCode::Char('k') | KeyCode::Up => app.menu_up(),
            KeyCode::Char('j') | KeyCode::Down => app.menu_down(),
            KeyCode::Enter => {
                execute_menu_action(app, conn).await;
            }
            _ => {}
        },

        // ── 输入模式 ──────────────────────────────────────────────────────────
        (ViewMode::Chat, InputMode::Editing, _) => match code {
            KeyCode::Esc => {
                app.input_mode = InputMode::Normal;
                app.cancel_reply();
            }
            KeyCode::Enter => {
                let content = app.get_input_and_clear();
                if !content.is_empty() {
                    send_message(app, conn, &content).await;
                }
            }
            KeyCode::Backspace => app.delete_char(),
            KeyCode::Delete => app.delete_char_forward(),
            KeyCode::Left => app.move_cursor_left(),
            KeyCode::Right => app.move_cursor_right(),
            KeyCode::Home => app.cursor_home(),
            KeyCode::End => app.cursor_end(),
            KeyCode::Char('u') if modifiers.contains(KeyModifiers::CONTROL) => app.clear_input(),
            KeyCode::Char(c) => app.insert_char(c),
            _ => {}
        },

        _ => {}
    }
}

async fn execute_menu_action(app: &mut App, conn: Option<&DaemonConnection>) {
    let selection = match app.menu_selection() {
        Some(s) => s,
        None => return,
    };
    let items = app.menu_items();
    let action = items.get(selection).copied().unwrap_or("");

    match action {
        "引用回复" => {
            app.start_reply();
        }
        "撤回消息" => {
            revoke_message(app, conn).await;
        }
        _ => {}
    }
}

async fn revoke_message(app: &mut App, conn: Option<&DaemonConnection>) {
    let msg_id = match app.selected_message.and_then(|i| app.messages.get(i)) {
        Some(m) => m.id,
        None => return,
    };

    let (Some(c), Some(aid)) = (conn, app.account_id.as_deref()) else {
        app.status_message = "未连接".to_string();
        return;
    };

    match c
        .send_request(
            "message.revoke",
            json!({
                "account_id": aid,
                "message_id": msg_id,
            }),
        )
        .await
    {
        Ok(_) => {
            if let Some(idx) = app.selected_message {
                if let Some(msg) = app.messages.get_mut(idx) {
                    msg.is_revoked = true;
                    msg.content = String::new();
                }
            }
            app.message_action = MessageAction::None;
            app.status_message = "消息已撤回".to_string();
        }
        Err(e) => {
            app.message_action = MessageAction::None;
            app.status_message = format!("撤回失败: {}", e);
        }
    }
}

async fn load_messages(app: &mut App, conn: Option<&DaemonConnection>) {
    let (Some(c), Some(aid), Some(cid)) = (
        conn,
        app.account_id.as_deref(),
        app.current_conversation_id.as_deref(),
    ) else {
        return;
    };
    match c
        .send_request(
            "conversation.messages",
            json!({
                "account_id": aid,
                "conversation_id": cid,
                "limit": 50,
            }),
        )
        .await
    {
        Ok(result) => {
            if let Some(msgs) = result.get("messages") {
                if let Ok(list) = serde_json::from_value::<Vec<Message>>(msgs.clone()) {
                    app.messages = list;
                    app.message_scroll = 0;
                }
            }
        }
        Err(e) => {
            app.status_message = format!("加载消息失败: {}", e);
        }
    }
}

async fn send_message(app: &mut App, conn: Option<&DaemonConnection>, content: &str) {
    let (Some(c), Some(aid), Some(cid)) = (
        conn,
        app.account_id.as_deref(),
        app.current_conversation_id.as_deref(),
    ) else {
        app.status_message = "未连接".to_string();
        return;
    };
    let cid_owned = cid.to_string();
    let content_owned = content.to_string();

    let reply_id = app.reply_to.as_ref().map(|m| m.id);

    match c
        .send_request(
            "message.send_text",
            json!({
                "account_id": aid,
                "conversation_id": cid_owned,
                "content": content_owned,
            }),
        )
        .await
    {
        Ok(result) => {
            let msg_id = result
                .get("message_id")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            let now = chrono::Local::now()
                .format("%Y-%m-%dT%H:%M:%S%:z")
                .to_string();
            let msg = Message {
                id: msg_id,
                conversation_id: cid_owned,
                sender_id: "mock_self".to_string(),
                sender_name: "我".to_string(),
                msg_type: "text".to_string(),
                content: content_owned,
                is_from_self: true,
                is_revoked: false,
                created_at: now,
            };
            app.messages.push(msg);
            app.message_scroll = 0;
            app.reply_to = None;
            app.status_message = String::new();
            // 发送后清除消息选中状态
            if reply_id.is_some() {
                app.selected_message = None;
            }
        }
        Err(e) => {
            app.status_message = format!("发送失败: {}", e);
        }
    }
}

fn handle_daemon_event(app: &mut App, method: &str, params: serde_json::Value) {
    match method {
        "event.new_message" => {
            if let Some(msg_val) = params.get("message") {
                if let Ok(msg) = serde_json::from_value::<Message>(msg_val.clone()) {
                    app.handle_new_message(msg);
                }
            }
        }
        "event.account_status" => {
            if let Some(status) = params.get("status").and_then(|v| v.as_str()) {
                app.account_status = status.to_string();
                if status == "online" {
                    app.status_message = "已登录".to_string();
                    app.need_load_conversations = true;
                }
            }
            if let Some(aid) = params.get("account_id").and_then(|v| v.as_str()) {
                if app.account_id.is_none() {
                    app.account_id = Some(aid.to_string());
                }
            }
        }
        "event.conversation_updated" => {
            if let Some(conv_val) = params.get("conversation") {
                if let Ok(conv) = serde_json::from_value::<Conversation>(conv_val.clone()) {
                    app.handle_conversation_updated(conv);
                }
            }
        }
        "event.login_qrcode" => {
            if let Some(url) = params.get("qrcode_url").and_then(|v| v.as_str()) {
                app.status_message = format!("请扫描二维码: {}", url);
            }
        }
        "_disconnected" => {
            app.connected = false;
            app.status_message = "与daemon断开连接".to_string();
        }
        _ => {}
    }
}
