mod app;
mod config;
mod connection;
mod event;
mod theme;
mod ui;

use app::{
    App, Contact, ContactFocus, Conversation, FocusPane, InputMode, MentionState, Message,
    MessageAction, SendStatus, ViewMode,
};
use std::fs;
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

    let conn =
        match DaemonConnection::connect(&config.daemon_host, config.daemon_port).await {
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
        let _ = c.send_request("ping", json!({})).await;

        if let Ok(result) = c.send_request("account.list", json!({})).await {
            if let Some(accounts) = result.get("accounts").and_then(|v| v.as_array()) {
                if let Some(acc) = accounts.first() {
                    app.account_id =
                        acc.get("id").and_then(|v| v.as_str()).map(String::from);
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

        if let Some(ref aid) = app.account_id.clone() {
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
                    }
                }
                if app.account_status == "online" {
                    app.status_message = "就绪".to_string();
                }
            }

            // 加载联系人
            if let Ok(result) = c
                .send_request("contact.list", json!({"account_id": aid}))
                .await
            {
                if let Some(contacts) = result.get("contacts") {
                    if let Ok(list) =
                        serde_json::from_value::<Vec<Contact>>(contacts.clone())
                    {
                        app.contacts = list;
                        app.rebuild_contact_filter();
                    }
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
                        if let Some(ref aid) = app.account_id.clone() {
                            if let Ok(result) = c
                                .send_request(
                                    "conversation.list",
                                    json!({"account_id": aid}),
                                )
                                .await
                            {
                                if let Some(convs) = result.get("conversations") {
                                    if let Ok(list) = serde_json::from_value::<
                                        Vec<Conversation>,
                                    >(
                                        convs.clone()
                                    ) {
                                        app.conversations = list;
                                        app.sort_conversations();
                                        app.status_message = "就绪".to_string();
                                    }
                                }
                            }
                            // 同步刷新联系人
                            if let Ok(r) = c
                                .send_request("contact.list", json!({"account_id": aid}))
                                .await
                            {
                                if let Some(contacts) = r.get("contacts") {
                                    if let Ok(list) =
                                        serde_json::from_value::<Vec<Contact>>(contacts.clone())
                                    {
                                        app.contacts = list;
                                        app.rebuild_contact_filter();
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

// ─── 键盘处理主入口 ────────────────────────────────────────────────────────────

async fn handle_key(
    app: &mut App,
    code: KeyCode,
    modifiers: KeyModifiers,
    conn: Option<&DaemonConnection>,
) {
    match &app.view_mode {
        ViewMode::Search => {
            handle_key_search(app, code, modifiers, conn).await;
            return;
        }
        ViewMode::ForwardPicker => {
            handle_key_forward(app, code, conn).await;
            return;
        }
        ViewMode::Contacts => {
            handle_key_contacts(app, code, modifiers, conn).await;
            return;
        }
        _ => {}
    }

    // 命令模式
    if app.input_mode == InputMode::Command {
        handle_key_command(app, code, conn).await;
        return;
    }

    // Tab / Shift+Tab 切换面板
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

    match (&app.view_mode.clone(), &app.input_mode.clone(), &app.focus_pane.clone()) {
        // ── 会话列表 ──────────────────────────────────────────────────────────
        (ViewMode::Conversations, InputMode::Normal, _)
        | (ViewMode::Chat, InputMode::Normal, FocusPane::ConversationList) => {
            handle_key_conv_list(app, code, conn).await;
        }

        // ── 消息列表（无菜单）────────────────────────────────────────────────
        (ViewMode::Chat, InputMode::Normal, FocusPane::MessageList)
            if app.message_action == MessageAction::None =>
        {
            handle_key_msg_list(app, code, modifiers, conn).await;
        }

        // ── 消息操作菜单 ──────────────────────────────────────────────────────
        (ViewMode::Chat, InputMode::Normal, FocusPane::MessageList) => {
            handle_key_menu(app, code, conn).await;
        }

        // ── 输入模式 ──────────────────────────────────────────────────────────
        (ViewMode::Chat, InputMode::Editing, _) => {
            handle_key_editing(app, code, modifiers, conn).await;
        }

        _ => {}
    }
}

async fn handle_key_conv_list(
    app: &mut App,
    code: KeyCode,
    conn: Option<&DaemonConnection>,
) {
    match code {
        KeyCode::Char('q') if app.view_mode == ViewMode::Conversations => {
            app.running = false;
        }
        KeyCode::Esc if app.view_mode == ViewMode::Chat => app.close_chat(),
        KeyCode::Char('j') | KeyCode::Down => app.move_conversation_down(),
        KeyCode::Char('k') | KeyCode::Up => app.move_conversation_up(),
        KeyCode::Char('?') => app.show_help = true,
        KeyCode::Char('/') => {
            app.open_search(false);
        }
        // F2 或 Ctrl+F 打开好友列表
        KeyCode::F(2) => {
            app.open_contacts();
        }
        KeyCode::Enter => {
            save_current_draft(app, conn).await;
            app.open_conversation();
            load_messages(app, conn).await;
            mark_read(app, conn).await;
        }
        _ => {}
    }
}

async fn handle_key_contacts(
    app: &mut App,
    code: KeyCode,
    modifiers: KeyModifiers,
    conn: Option<&DaemonConnection>,
) {
    // 过滤模式（contact_focus == List，输入字符过滤）
    match (&app.contact_focus.clone(), code) {
        // Tab：在列表和详情之间切换焦点
        (_, KeyCode::Tab) | (_, KeyCode::BackTab) => {
            app.contact_focus = match app.contact_focus {
                ContactFocus::List => ContactFocus::Detail,
                ContactFocus::Detail => ContactFocus::List,
            };
        }
        // Esc：退出好友面板
        (_, KeyCode::Esc) | (_, KeyCode::F(2)) => {
            app.close_contacts();
        }
        // 列表焦点下的导航
        (ContactFocus::List, KeyCode::Char('j')) | (ContactFocus::List, KeyCode::Down) => {
            app.contact_move_down();
        }
        (ContactFocus::List, KeyCode::Char('k')) | (ContactFocus::List, KeyCode::Up) => {
            app.contact_move_up();
        }
        // Enter / i：发起与该好友的会话
        (_, KeyCode::Enter) | (ContactFocus::Detail, KeyCode::Char('i')) => {
            open_contact_chat(app, conn).await;
        }
        // Backspace：删除过滤词
        (ContactFocus::List, KeyCode::Backspace) => {
            app.contact_filter_pop();
        }
        // Ctrl+U：清空过滤词
        (ContactFocus::List, KeyCode::Char('u'))
            if modifiers.contains(KeyModifiers::CONTROL) =>
        {
            app.contact_filter.clear();
            app.rebuild_contact_filter();
        }
        // 普通字符：过滤
        (ContactFocus::List, KeyCode::Char(c)) => {
            app.contact_filter_push(c);
        }
        _ => {}
    }
}

/// 打开与选中好友的会话（如果会话不存在则先创建）
async fn open_contact_chat(app: &mut App, conn: Option<&DaemonConnection>) {
    let contact_id = match app.selected_contact().map(|c| c.id.clone()) {
        Some(id) => id,
        None => return,
    };
    let contact_name = app
        .selected_contact()
        .map(|c| {
            if !c.remark_name.is_empty() {
                c.remark_name.clone()
            } else {
                c.nickname.clone()
            }
        })
        .unwrap_or_default();

    // 关闭好友面板，返回会话列表视图
    app.close_contacts();

    // 在会话列表里找有没有该联系人对应的会话
    if let Some(pos) = app.conversations.iter().position(|c| c.id == contact_id) {
        app.selected_conversation = pos;
    } else {
        // 没有会话记录：创建一个本地空 conversation 并置顶
        let new_conv = Conversation {
            id: contact_id.clone(),
            display_name: contact_name.clone(),
            conv_type: "private".to_string(),
            last_message: String::new(),
            last_message_at: String::new(),
            unread_count: 0,
            draft: String::new(),
        };
        app.conversations.insert(0, new_conv);
        app.selected_conversation = 0;
    }

    save_current_draft(app, conn).await;
    app.open_conversation();
    load_messages(app, conn).await;
    mark_read(app, conn).await;
}

async fn handle_key_msg_list(
    app: &mut App,
    code: KeyCode,
    _modifiers: KeyModifiers,
    conn: Option<&DaemonConnection>,
) {
    match code {
        KeyCode::Esc | KeyCode::Char('q') => {
            if app.selected_message.is_some() {
                app.deselect_message();
            } else {
                save_current_draft(app, conn).await;
                app.close_chat();
            }
        }
        KeyCode::Char('i') | KeyCode::Enter if app.selected_message.is_none() => {
            app.input_mode = InputMode::Editing;
        }
        KeyCode::Char('/') if app.selected_message.is_none() => {
            app.open_search(app.current_conversation_id.is_some());
        }
        KeyCode::Char('k') | KeyCode::Up => {
            app.move_message_up();
            if app.selected_message == Some(0) && !app.loading_more && app.has_more_messages {
                load_more_messages(app, conn).await;
            }
        }
        KeyCode::Char('j') | KeyCode::Down => app.move_message_down(),
        KeyCode::PageUp => {
            app.scroll_messages_up();
            // 滚到顶时触发加载更多
            if app.message_scroll > 0 && !app.loading_more && app.has_more_messages {
                load_more_messages(app, conn).await;
            }
        }
        KeyCode::PageDown => app.scroll_messages_down(),
        KeyCode::Enter if app.selected_message.is_some() => app.open_message_menu(),
        // o：打开媒体文件（图片/文件/视频）
        KeyCode::Char('o') => open_media(app),
        // p：播放语音
        KeyCode::Char('p') => play_voice(app),
        KeyCode::Char('?') => app.show_help = true,
        _ => {}
    }
}

async fn handle_key_menu(
    app: &mut App,
    code: KeyCode,
    conn: Option<&DaemonConnection>,
) {
    match code {
        KeyCode::Esc | KeyCode::Char('q') => app.close_menu(),
        KeyCode::Char('k') | KeyCode::Up => app.menu_up(),
        KeyCode::Char('j') | KeyCode::Down => app.menu_down(),
        KeyCode::Enter => execute_menu_action(app, conn).await,
        _ => {}
    }
}

async fn handle_key_editing(
    app: &mut App,
    code: KeyCode,
    modifiers: KeyModifiers,
    conn: Option<&DaemonConnection>,
) {
    // @提及选择器激活时，先处理选择器按键
    if app.mention_state != MentionState::Inactive {
        match code {
            KeyCode::Esc => {
                app.close_mention();
                return;
            }
            KeyCode::Up | KeyCode::Char('k') if modifiers == KeyModifiers::NONE => {
                app.mention_up();
                return;
            }
            KeyCode::Down | KeyCode::Char('j') if modifiers == KeyModifiers::NONE => {
                app.mention_down();
                return;
            }
            KeyCode::Enter | KeyCode::Tab => {
                app.confirm_mention();
                return;
            }
            KeyCode::Backspace => {
                let filter_empty = app.mention_filter().is_empty();
                if filter_empty {
                    // @ 后面没有字了，关闭选择器并删除 @
                    app.close_mention();
                    app.delete_char();
                } else {
                    app.mention_filter_pop();
                    app.delete_char();
                }
                return;
            }
            KeyCode::Char(c) if modifiers == KeyModifiers::NONE => {
                app.insert_char(c);
                app.mention_filter_push(c);
                return;
            }
            _ => {}
        }
    }

    match code {
        KeyCode::Esc => {
            app.input_mode = InputMode::Normal;
            app.cancel_reply();
        }
        KeyCode::Enter if modifiers.contains(KeyModifiers::SHIFT) => {
            app.insert_newline();
        }
        KeyCode::Enter => {
            let content = app.get_input_and_clear();
            if !content.is_empty() {
                send_message(app, conn, &content).await;
            }
        }
        KeyCode::Char('/') if app.input_is_empty() => {
            app.input_mode = InputMode::Normal;
            app.start_command();
        }
        // Ctrl+I：发送图片
        KeyCode::Char('i') if modifiers.contains(KeyModifiers::CONTROL) => {
            send_file_prompt(app, conn, "image").await;
        }
        // Ctrl+A：发送文件
        KeyCode::Char('a') if modifiers.contains(KeyModifiers::CONTROL) => {
            send_file_prompt(app, conn, "file").await;
        }
        KeyCode::Backspace => app.delete_char(),
        KeyCode::Delete => app.delete_char_forward(),
        KeyCode::Left => app.move_cursor_left(),
        KeyCode::Right => app.move_cursor_right(),
        KeyCode::Home => app.cursor_home(),
        KeyCode::End => app.cursor_end(),
        KeyCode::Char('u') if modifiers.contains(KeyModifiers::CONTROL) => {
            app.clear_input();
        }
        // @ 触发群成员选择器（仅群聊）
        KeyCode::Char('@') if app.is_group_chat() => {
            app.insert_char('@');
            app.open_mention();
        }
        KeyCode::Char(c) => app.insert_char(c),
        _ => {}
    }
}

async fn handle_key_command(
    app: &mut App,
    code: KeyCode,
    conn: Option<&DaemonConnection>,
) {
    match code {
        KeyCode::Esc => app.cancel_command(),
        KeyCode::Backspace => {
            if app.command_input.is_empty() {
                app.cancel_command();
            } else {
                app.command_pop();
            }
        }
        KeyCode::Enter => {
            let cmd = app.get_command();
            app.cancel_command();
            execute_command(app, &cmd, conn).await;
        }
        KeyCode::Char(c) => app.command_push(c),
        _ => {}
    }
}

async fn handle_key_search(
    app: &mut App,
    code: KeyCode,
    _modifiers: KeyModifiers,
    conn: Option<&DaemonConnection>,
) {
    match code {
        KeyCode::Esc => app.close_search(),
        KeyCode::Enter if !app.search_query.is_empty() => {
            // 跳转到搜索结果里选中的消息所在会话
            jump_to_search_result(app, conn).await;
        }
        KeyCode::Backspace => {
            app.search_query.pop();
        }
        KeyCode::Up | KeyCode::Char('k') => app.search_up(),
        KeyCode::Down | KeyCode::Char('j') => app.search_down(),
        KeyCode::Char(c) => {
            app.search_query.push(c);
            do_search(app, conn).await;
        }
        _ => {}
    }
}

async fn handle_key_forward(
    app: &mut App,
    code: KeyCode,
    conn: Option<&DaemonConnection>,
) {
    match code {
        KeyCode::Esc | KeyCode::Char('q') => app.cancel_forward(),
        KeyCode::Char('k') | KeyCode::Up => app.forward_up(),
        KeyCode::Char('j') | KeyCode::Down => app.forward_down(),
        KeyCode::Enter => do_forward(app, conn).await,
        _ => {}
    }
}

// ─── 命令执行 ──────────────────────────────────────────────────────────────────

async fn execute_command(
    app: &mut App,
    cmd: &str,
    conn: Option<&DaemonConnection>,
) {
    let parts: Vec<&str> = cmd.splitn(2, ' ').collect();
    let name = parts[0].trim_start_matches('/');
    let arg = parts.get(1).copied().unwrap_or("").trim();

    match name {
        "search" | "s" => {
            if arg.is_empty() {
                app.open_search(app.current_conversation_id.is_some());
            } else {
                app.search_query = arg.to_string();
                app.search_in_conversation = app.current_conversation_id.is_some();
                app.view_mode = ViewMode::Search;
                do_search(app, conn).await;
            }
        }
        "logout" => {
            if let (Some(c), Some(aid)) = (conn, app.account_id.as_deref()) {
                let _ = c
                    .send_request("account.logout", json!({"account_id": aid}))
                    .await;
                app.account_status = "offline".to_string();
                app.account_id = None;
                app.conversations.clear();
                app.messages.clear();
                app.close_chat();
                app.status_message = "已登出".to_string();
            }
        }
        "export" | "e" => {
            let fmt = if arg.is_empty() { "json" } else { arg };
            do_export(app, fmt, conn).await;
        }
        "help" | "h" => {
            app.show_help = true;
        }
        "clear" => {
            app.clear_input();
            app.status_message = String::new();
        }
        // /sendimg <path>
        "sendimg" | "sendimage" => {
            if arg.is_empty() {
                app.status_message = "用法: /sendimg <图片路径>".to_string();
            } else {
                do_send_file(app, arg, "image", conn).await;
            }
        }
        // /sendfile <path>
        "sendfile" => {
            if arg.is_empty() {
                app.status_message = "用法: /sendfile <文件路径>".to_string();
            } else {
                do_send_file(app, arg, "file", conn).await;
            }
        }
        // /notify on|off
        "notify" => {
            match arg {
                "off" | "0" | "false" => {
                    app.notifications_enabled = false;
                    app.status_message = "桌面通知已关闭".to_string();
                }
                _ => {
                    app.notifications_enabled = true;
                    app.status_message = "桌面通知已开启".to_string();
                }
            }
        }
        _ => {
            app.status_message = format!("未知命令: /{}", name);
        }
    }
}

async fn do_send_file(
    app: &mut App,
    path: &str,
    kind: &str,
    conn: Option<&DaemonConnection>,
) {
    // 检查文件是否存在
    if !std::path::Path::new(path).exists() {
        app.status_message = format!("文件不存在: {}", path);
        return;
    }

    let (Some(c), Some(aid), Some(cid)) = (
        conn,
        app.account_id.as_deref(),
        app.current_conversation_id.as_deref(),
    ) else {
        app.status_message = "请先打开一个会话".to_string();
        return;
    };

    let method = if kind == "image" { "message.send_image" } else { "message.send_file" };
    app.status_message = format!("正在发送{}...", if kind == "image" { "图片" } else { "文件" });

    match c
        .send_request(
            method,
            json!({
                "account_id": aid,
                "conversation_id": cid,
                "path": path,
            }),
        )
        .await
    {
        Ok(_) => {
            let filename = std::path::Path::new(path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(path);
            // 本地插入占位消息
            let now = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%:z").to_string();
            let placeholder = Message {
                id: -(app.messages.len() as i64 + 1),
                conversation_id: cid.to_string(),
                sender_id: "mock_self".to_string(),
                sender_name: "我".to_string(),
                msg_type: kind.to_string(),
                content: path.to_string(),
                is_from_self: true,
                is_revoked: false,
                original_content: String::new(),
                created_at: now,
                send_status: Some(SendStatus::Sent),
            };
            app.messages.push(placeholder);
            app.message_scroll = 0;
            app.status_message = format!("已发送: {}", filename);
        }
        Err(e) => {
            app.status_message = format!("发送失败: {}", e);
        }
    }
}

async fn do_export(app: &mut App, format: &str, conn: Option<&DaemonConnection>) {
    let (Some(c), Some(aid), Some(cid)) = (
        conn,
        app.account_id.as_deref(),
        app.current_conversation_id.as_deref(),
    ) else {
        app.status_message = "请先打开一个会话再导出".to_string();
        return;
    };

    let fmt = match format {
        "html" | "h" => "html",
        _ => "json",
    };

    app.status_message = format!("正在导出 {}...", fmt.to_uppercase());

    match c
        .send_request(
            "message.export",
            json!({
                "account_id": aid,
                "conversation_id": cid,
                "format": fmt,
            }),
        )
        .await
    {
        Ok(result) => {
            let content = result
                .get("content")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let name = result
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("export")
                .to_string();
            let count = result.get("count").and_then(|v| v.as_i64()).unwrap_or(0);

            let filename = format!(
                "{}-{}.{}",
                sanitize_filename(&name),
                chrono::Local::now().format("%Y%m%d_%H%M%S"),
                fmt
            );

            match fs::write(&filename, content.as_bytes()) {
                Ok(_) => {
                    app.status_message =
                        format!("已导出 {} 条消息 → {}", count, filename);
                }
                Err(e) => {
                    app.status_message = format!("写入文件失败: {}", e);
                }
            }
        }
        Err(e) => {
            app.status_message = format!("导出失败: {}", e);
        }
    }
}

fn sanitize_filename(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(30)
        .collect()
}

// ─── 菜单执行 ──────────────────────────────────────────────────────────────────

async fn execute_menu_action(app: &mut App, conn: Option<&DaemonConnection>) {
    let selection = match app.menu_selection() {
        Some(s) => s,
        None => return,
    };
    let items = app.menu_items();
    let action = items.get(selection).copied().unwrap_or("");

    match action {
        "引用回复" => app.start_reply(),
        "转发消息" => app.start_forward(),
        "撤回消息" => revoke_message(app, conn).await,
        _ => {}
    }
}

// ─── 搜索 ──────────────────────────────────────────────────────────────────────

async fn do_search(app: &mut App, conn: Option<&DaemonConnection>) {
    let (Some(c), Some(aid)) = (conn, app.account_id.as_deref()) else {
        return;
    };
    if app.search_query.len() < 1 {
        app.search_results.clear();
        return;
    }

    let params = if app.search_in_conversation {
        if let Some(ref cid) = app.current_conversation_id {
            json!({
                "account_id": aid,
                "conversation_id": cid,
                "query": app.search_query,
                "limit": 50,
            })
        } else {
            json!({"account_id": aid, "query": app.search_query, "limit": 50})
        }
    } else {
        json!({"account_id": aid, "query": app.search_query, "limit": 50})
    };

    match c.send_request("message.search", params).await {
        Ok(result) => {
            if let Some(msgs) = result.get("messages") {
                if let Ok(list) = serde_json::from_value::<Vec<Message>>(msgs.clone()) {
                    app.search_results = list;
                    app.search_selected = 0;
                }
            }
        }
        Err(e) => {
            app.status_message = format!("搜索失败: {}", e);
        }
    }
}

async fn jump_to_search_result(app: &mut App, conn: Option<&DaemonConnection>) {
    if let Some(msg) = app.search_results.get(app.search_selected).cloned() {
        let cid = msg.conversation_id.clone();
        app.close_search();

        // 切换到对应会话
        if let Some(pos) = app.conversations.iter().position(|c| c.id == cid) {
            app.selected_conversation = pos;
            save_current_draft(app, conn).await;
            app.open_conversation();
            load_messages(app, conn).await;
            mark_read(app, conn).await;
        }
    }
}

// ─── 转发 ──────────────────────────────────────────────────────────────────────

async fn do_forward(app: &mut App, conn: Option<&DaemonConnection>) {
    let forward_msg = match app.forward_message.take() {
        Some(m) => m,
        None => return,
    };
    let target_conv = match app.conversations.get(app.forward_selected) {
        Some(c) => c.id.clone(),
        None => return,
    };

    app.view_mode = ViewMode::Chat;

    if forward_msg.content.is_empty() {
        app.status_message = "无法转发该类型消息".to_string();
        return;
    }

    let content = format!("[转发] {}", forward_msg.content);
    let (Some(c), Some(aid)) = (conn, app.account_id.as_deref()) else {
        app.status_message = "未连接".to_string();
        return;
    };

    match c
        .send_request(
            "message.send_text",
            json!({
                "account_id": aid,
                "conversation_id": target_conv,
                "content": content,
            }),
        )
        .await
    {
        Ok(_) => {
            app.status_message = format!(
                "已转发到 {}",
                app.conversations
                    .get(app.forward_selected)
                    .map(|c| c.display_name.as_str())
                    .unwrap_or("目标会话")
            );
        }
        Err(e) => {
            app.status_message = format!("转发失败: {}", e);
        }
    }
}

// ─── 辅助函数 ──────────────────────────────────────────────────────────────────

async fn save_current_draft(app: &mut App, conn: Option<&DaemonConnection>) {
    let (Some(c), Some(aid), Some(cid)) = (
        conn,
        app.account_id.as_deref(),
        app.current_conversation_id.as_deref(),
    ) else {
        return;
    };
    if app.input_is_empty() {
        return;
    }
    let draft = app.input_lines.join("\n");
    let _ = c
        .send_request(
            "conversation.save_draft",
            json!({
                "account_id": aid,
                "conversation_id": cid,
                "draft": draft,
            }),
        )
        .await;
}

async fn mark_read(app: &mut App, conn: Option<&DaemonConnection>) {
    let (Some(c), Some(aid), Some(cid)) = (
        conn,
        app.account_id.as_deref(),
        app.current_conversation_id.as_deref(),
    ) else {
        return;
    };
    let _ = c
        .send_request(
            "conversation.mark_read",
            json!({"account_id": aid, "conversation_id": cid}),
        )
        .await;

    // 本地更新未读数
    if let Some(conv) = app
        .conversations
        .iter_mut()
        .find(|c| c.id == cid)
    {
        conv.unread_count = 0;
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
            json!({"account_id": aid, "message_id": msg_id}),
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

const PAGE_SIZE: i64 = 50;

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
                "limit": PAGE_SIZE,
            }),
        )
        .await
    {
        Ok(result) => {
            if let Some(msgs) = result.get("messages") {
                if let Ok(list) = serde_json::from_value::<Vec<Message>>(msgs.clone()) {
                    app.has_more_messages = list.len() as i64 >= PAGE_SIZE;
                    app.messages = list;
                    app.message_scroll = 0;
                }
            }
        }
        Err(e) => {
            app.status_message = format!("加载消息失败: {}", e);
        }
    }

    // 群聊：加载成员列表（供 @ 提及使用）
    if app.is_group_chat() {
        load_group_members(app, conn).await;
    } else {
        app.group_members.clear();
    }
}

async fn load_group_members(app: &mut App, conn: Option<&DaemonConnection>) {
    let (Some(c), Some(aid), Some(cid)) = (
        conn,
        app.account_id.as_deref(),
        app.current_conversation_id.as_deref(),
    ) else {
        return;
    };
    if let Ok(result) = c
        .send_request(
            "contact.members",
            json!({"account_id": aid, "conversation_id": cid}),
        )
        .await
    {
        if let Some(members) = result.get("members").and_then(|v| v.as_array()) {
            app.group_members = members
                .iter()
                .filter_map(|m| {
                    let id = m.get("id").and_then(|v| v.as_str())?.to_string();
                    let name = m.get("name").and_then(|v| v.as_str())?.to_string();
                    Some((id, name))
                })
                .collect();
            app.rebuild_mention_filter();
        }
    }
}

async fn load_more_messages(app: &mut App, conn: Option<&DaemonConnection>) {
    let (Some(c), Some(aid), Some(cid)) = (
        conn,
        app.account_id.as_deref(),
        app.current_conversation_id.as_deref(),
    ) else {
        return;
    };
    let oldest_id = match app.messages.first().map(|m| m.id) {
        Some(id) if id > 0 => id,
        _ => return,
    };

    app.loading_more = true;
    app.status_message = "加载更多消息...".to_string();

    match c
        .send_request(
            "conversation.messages",
            json!({
                "account_id": aid,
                "conversation_id": cid,
                "limit": PAGE_SIZE,
                "before_id": oldest_id,
            }),
        )
        .await
    {
        Ok(result) => {
            if let Some(msgs) = result.get("messages") {
                if let Ok(mut older) = serde_json::from_value::<Vec<Message>>(msgs.clone()) {
                    let loaded = older.len();
                    app.has_more_messages = loaded as i64 >= PAGE_SIZE;
                    // older 是倒序（最新在前），先反转再 prepend
                    older.reverse();
                    let prev_count = app.messages.len();
                    older.extend(app.messages.drain(..));
                    app.messages = older;
                    // 保持滚动位置：新消息插入顶部，选中索引偏移
                    let added = app.messages.len() - prev_count;
                    if let Some(ref mut sel) = app.selected_message {
                        *sel += added;
                    }
                    app.status_message = if loaded == 0 {
                        "已加载全部历史消息".to_string()
                    } else {
                        format!("已加载 {} 条历史消息", loaded)
                    };
                }
            }
        }
        Err(e) => {
            app.status_message = format!("加载失败: {}", e);
        }
    }
    app.loading_more = false;
}

/// 打开媒体文件（图片/视频/文件）
fn open_media(app: &mut App) {
    let Some(idx) = app.selected_message else {
        app.status_message = "请先选中一条消息（j/k 选择）".to_string();
        return;
    };
    let Some(msg) = app.messages.get(idx) else { return };

    let media_types = ["image", "video", "file", "voice"];
    if !media_types.contains(&msg.msg_type.as_str()) {
        app.status_message = "该消息不是媒体类型".to_string();
        return;
    }

    // content 存储了文件路径或 URL
    let path = if msg.content.is_empty() {
        app.status_message = "媒体文件尚未下载".to_string();
        return;
    } else {
        msg.content.clone()
    };

    let open_cmd = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    match std::process::Command::new(open_cmd).arg(&path).spawn() {
        Ok(_) => app.status_message = format!("已打开: {}", path),
        Err(e) => app.status_message = format!("打开失败: {}", e),
    }
}

/// 播放语音消息
fn play_voice(app: &mut App) {
    let Some(idx) = app.selected_message else {
        app.status_message = "请先选中一条消息".to_string();
        return;
    };
    let Some(msg) = app.messages.get(idx) else { return };
    if msg.msg_type != "voice" {
        app.status_message = "该消息不是语音消息".to_string();
        return;
    }
    if msg.content.is_empty() {
        app.status_message = "语音文件尚未下载".to_string();
        return;
    }

    let play_cmd = if cfg!(target_os = "macos") {
        ("afplay", vec![msg.content.clone()])
    } else {
        ("aplay", vec![msg.content.clone()])
    };
    match std::process::Command::new(play_cmd.0).args(&play_cmd.1).spawn() {
        Ok(_) => app.status_message = "正在播放语音...".to_string(),
        Err(e) => app.status_message = format!("播放失败: {}", e),
    }
}

/// 发送文件/图片（弹出路径输入框）
async fn send_file_prompt(app: &mut App, conn: Option<&DaemonConnection>, kind: &str) {
    // 由于 TUI 没有系统文件选择器，采用命令输入路径的方式：
    // 把文件路径放入命令输入框，用户确认后发送
    let hint = if kind == "image" {
        "/sendimg <文件路径>"
    } else {
        "/sendfile <文件路径>"
    };
    app.input_mode = InputMode::Normal;
    app.start_command();
    let prefix = if kind == "image" { "sendimg " } else { "sendfile " };
    for c in prefix.chars() {
        app.command_push(c);
    }
    app.status_message = format!("输入{}路径后按 Enter 发送", hint);
    let _ = conn; // 实际发送在 execute_command 里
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
    let now = chrono::Local::now()
        .format("%Y-%m-%dT%H:%M:%S%:z")
        .to_string();

    // 先乐观地插入本地消息，状态为 Sending
    let temp_id = -(app.messages.len() as i64 + 1);
    let temp_msg = Message {
        id: temp_id,
        conversation_id: cid_owned.clone(),
        sender_id: "mock_self".to_string(),
        sender_name: "我".to_string(),
        msg_type: "text".to_string(),
        content: content_owned.clone(),
        is_from_self: true,
        is_revoked: false,
        original_content: String::new(),
        created_at: now.clone(),
        send_status: Some(SendStatus::Sending),
    };
    app.messages.push(temp_msg);
    app.message_scroll = 0;
    app.reply_to = None;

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
            // 更新本地消息 id 和状态
            if let Some(msg) = app.messages.iter_mut().find(|m| m.id == temp_id) {
                msg.id = msg_id;
                msg.send_status = Some(SendStatus::Sent);
            }
            app.status_message = String::new();
        }
        Err(e) => {
            if let Some(msg) = app.messages.iter_mut().find(|m| m.id == temp_id) {
                msg.send_status = Some(SendStatus::Failed);
            }
            app.status_message = format!("发送失败: {}", e);
        }
    }
}

/// 发送桌面通知（macOS / Linux）
fn send_desktop_notification(title: &str, body: &str) {
    #[cfg(target_os = "macos")]
    {
        let script = format!(
            "display notification \"{}\" with title \"{}\"",
            body.replace('"', "'"),
            title.replace('"', "'")
        );
        let _ = std::process::Command::new("osascript")
            .args(["-e", &script])
            .spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("notify-send")
            .args([title, body, "--expire-time=5000"])
            .spawn();
    }
}

fn handle_daemon_event(app: &mut App, method: &str, params: serde_json::Value) {
    match method {
        "event.new_message" => {
            if let Some(msg_val) = params.get("message") {
                if let Ok(msg) = serde_json::from_value::<Message>(msg_val.clone()) {
                    // 桌面通知：不是自己发的消息，且当前不在该会话时通知
                    if app.notifications_enabled && !msg.is_from_self {
                        let is_current = app
                            .current_conversation_id
                            .as_deref()
                            .map(|id| id == msg.conversation_id)
                            .unwrap_or(false);
                        if !is_current {
                            let conv_name = app
                                .conversations
                                .iter()
                                .find(|c| c.id == msg.conversation_id)
                                .map(|c| c.display_name.as_str())
                                .unwrap_or("微信消息");
                            let body = if msg.content.is_empty() {
                                format!("[{}]", msg.msg_type)
                            } else {
                                let preview: String = msg.content.chars().take(50).collect();
                                if msg.is_from_self { preview } else {
                                    format!("{}: {}", msg.sender_name, preview)
                                }
                            };
                            send_desktop_notification(conv_name, &body);
                        }
                    }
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
                if let Ok(conv) =
                    serde_json::from_value::<Conversation>(conv_val.clone())
                {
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
