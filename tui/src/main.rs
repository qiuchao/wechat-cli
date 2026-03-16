mod app;
mod config;
mod connection;
mod event;
mod theme;
mod ui;

use app::{App, Conversation, InputMode, Message, ViewMode};
use config::TuiConfig;
use connection::DaemonConnection;
use event::AppEvent;
use theme::Theme;

use crossterm::event::{KeyCode, KeyEventKind, KeyModifiers};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen};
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

    // Keyboard reader thread (blocking crossterm polling)
    let key_tx = event_tx.clone();
    std::thread::spawn(move || {
        loop {
            if crossterm::event::poll(std::time::Duration::from_millis(50)).unwrap_or(false) {
                if let Ok(crossterm::event::Event::Key(key)) = crossterm::event::read() {
                    if key_tx.send(AppEvent::Key(key)).is_err() {
                        break;
                    }
                }
            }
        }
    });

    // Tick task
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

    // Daemon connection
    let conn = match DaemonConnection::connect(&config.daemon_host, config.daemon_port).await {
        Ok((c, daemon_event_rx)) => {
            app.connected = true;
            app.status_message = "已连接".to_string();

            let daemon_tx = event_tx.clone();
            tokio::spawn(async move {
                let mut rx = daemon_event_rx;
                while let Some((method, params)) = rx.recv().await {
                    if daemon_tx.send(AppEvent::DaemonEvent(method, params)).is_err() {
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

    // Initial setup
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

    // Main event loop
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
                                    if let Ok(list) =
                                        serde_json::from_value::<Vec<Conversation>>(convs.clone())
                                    {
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
    match (&app.view_mode, &app.input_mode) {
        (ViewMode::Conversations, InputMode::Normal) => match code {
            KeyCode::Char('q') => app.running = false,
            KeyCode::Char('j') | KeyCode::Down => app.move_conversation_down(),
            KeyCode::Char('k') | KeyCode::Up => app.move_conversation_up(),
            KeyCode::Char('?') => app.show_help = true,
            KeyCode::Enter => {
                app.open_conversation();
                load_messages(app, conn).await;
            }
            _ => {}
        },
        (ViewMode::Chat, InputMode::Normal) => match code {
            KeyCode::Esc | KeyCode::Char('q') => app.close_chat(),
            KeyCode::Char('i') | KeyCode::Enter => app.input_mode = InputMode::Editing,
            KeyCode::Char('j') | KeyCode::Down => app.scroll_messages_down(),
            KeyCode::Char('k') | KeyCode::Up => app.scroll_messages_up(),
            KeyCode::Char('?') => app.show_help = true,
            _ => {}
        },
        (ViewMode::Chat, InputMode::Editing) => match code {
            KeyCode::Esc => app.input_mode = InputMode::Normal,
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
            let now = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%:z").to_string();
            let msg = Message {
                id: msg_id,
                conversation_id: cid_owned,
                sender_id: "mock_self".to_string(),
                sender_name: "我".to_string(),
                msg_type: "text".to_string(),
                content: content_owned,
                is_from_self: true,
                created_at: now,
            };
            app.messages.push(msg);
            app.message_scroll = 0;
            app.status_message = String::new();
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
