mod app;
mod clipboard;
mod config;
mod connection;
mod event;
mod theme;
mod ui;

use app::{
    App, AutoReplyRule, Contact, ContactFocus, Conversation, ConvInfo, FocusPane, FriendRequest,
    GroupMember, InputMode, MentionState, Message, MessageAction, SendStatus, ViewMode,
    is_in_dnd, MSG_SCROLL_BOTTOM,
};
use std::fs;
use config::{TuiConfig, TuiState};
use connection::DaemonConnection;
use event::AppEvent;
use theme::{Theme, ThemeKind};

use crossterm::event::{KeyCode, KeyEventKind, KeyModifiers};
use crossterm::event::{
    KeyboardEnhancementFlags, PushKeyboardEnhancementFlags, PopKeyboardEnhancementFlags,
    EnableBracketedPaste, DisableBracketedPaste,
};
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
    let _ = crossterm::execute!(io::stdout(), DisableBracketedPaste);
    let _ = crossterm::execute!(io::stdout(), PopKeyboardEnhancementFlags);
    let _ = crossterm::execute!(io::stdout(), LeaveAlternateScreen);
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    enable_raw_mode()?;
    crossterm::execute!(io::stdout(), EnterAlternateScreen)?;
    // 启用 Bracketed Paste，使粘贴内容作为整体处理而不是逐字符按键
    let _ = crossterm::execute!(io::stdout(), EnableBracketedPaste);
    // 启用增强键盘协议，使终端正确上报 Shift+Enter、Ctrl+Enter 等组合键
    let _ = crossterm::execute!(
        io::stdout(),
        PushKeyboardEnhancementFlags(
            KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
            | KeyboardEnhancementFlags::REPORT_ALL_KEYS_AS_ESCAPE_CODES
        )
    );
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    // 解析命令行参数：--config <path>  --port <port>
    let args: Vec<String> = std::env::args().collect();
    let config_path = args.windows(2)
        .find(|w| w[0] == "--config")
        .map(|w| w[1].as_str());
    let port_override = args.windows(2)
        .find(|w| w[0] == "--port")
        .and_then(|w| w[1].parse::<u16>().ok());

    let mut config = TuiConfig::load(config_path);
    if let Some(port) = port_override {
        config.daemon_port = port;
    }
    let tui_state = TuiState::load();
    let mut theme = if let Some(kind) = ThemeKind::from_str(&tui_state.theme) {
        Theme::from_kind(&kind)
    } else if let Some(kind) = ThemeKind::from_str(&config.theme) {
        Theme::from_kind(&kind)
    } else {
        Theme::solarized()
    };
    if let Some(ref custom) = config.custom_theme {
        theme.apply_custom(custom);
    }
    let mut app = App::new();
    app.input_max_lines = config.input_max_lines;
    app.vim_mode = config.vim_mode;
    app.keybindings = config.keybindings.clone();

    let (event_tx, mut event_rx) = mpsc::unbounded_channel::<AppEvent>();

    let key_tx = event_tx.clone();
    std::thread::spawn(move || loop {
        if crossterm::event::poll(std::time::Duration::from_millis(50)).unwrap_or(false) {
            match crossterm::event::read() {
                Ok(crossterm::event::Event::Key(key)) => {
                    if key_tx.send(AppEvent::Key(key)).is_err() {
                        break;
                    }
                }
                Ok(crossterm::event::Event::Paste(text)) => {
                    if key_tx.send(AppEvent::Paste(text)).is_err() {
                        break;
                    }
                }
                _ => {}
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

    // 重连定时器：每 3 秒触发一次（断线后使用）
    let reconnect_tx = event_tx.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(3));
        loop {
            interval.tick().await;
            if reconnect_tx.send(AppEvent::ReconnectTick).is_err() {
                break;
            }
        }
    });

    let mut conn =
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
                app.reconnect_attempts = 1;
                app.status_message = format!("连接失败: {}", e);
                None
            }
        };

    if let Some(ref c) = conn {
        let _ = c.send_request("ping", json!({})).await;

        if let Ok(result) = c.send_request("account.list", json!({})).await {
            if let Some(accounts) = result.get("accounts").and_then(|v| v.as_array()) {
                if let Some(acc) = accounts.iter().find(|a| {
                    a.get("status").and_then(|v| v.as_str()) == Some("online")
                }).or_else(|| accounts.first()) {
                    let status = acc.get("status").and_then(|v| v.as_str()).unwrap_or("unknown");
                    if status == "online" {
                        app.account_id =
                            acc.get("id").and_then(|v| v.as_str()).map(String::from);
                        app.account_status = status.to_string();
                    }
                }
            }
        }

        if app.account_id.is_none() || app.account_status != "online" {
            let login_name = app.account_id.as_deref()
                .and_then(|id| id.strip_prefix("acc_"))
                .unwrap_or("default")
                .to_string();
            app.status_message = "正在登录...".to_string();
            match c
                .send_request("account.login", json!({"name": login_name}))
                .await
            {
                Ok(result) => {
                    app.account_id = result
                        .get("account_id")
                        .and_then(|v| v.as_str())
                        .map(String::from);
                    if let Some(url) = result.get("qrcode_url").and_then(|v| v.as_str()) {
                        if !url.is_empty() {
                            app.qrcode_text = generate_qrcode_text(url);
                            app.qrcode_status = "waiting".to_string();
                            app.status_message = "请用微信扫描二维码登录（Esc 关闭）".to_string();
                        } else {
                            app.status_message = "正在登录，等待二维码...".to_string();
                        }
                    } else {
                        app.status_message = "正在登录，等待二维码...".to_string();
                    }
                }
                Err(e) => {
                    if e.contains("超时") {
                        app.status_message = "登录中，等待二维码...".to_string();
                    } else {
                        app.status_message = format!("登录失败: {}", e);
                    }
                }
            }
        }

        if let Some(ref aid) = app.account_id.clone() {
            app.status_message = "加载中...".to_string();
            let _ = terminal.draw(|f| ui::render(f, &app, &theme));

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

            if let Ok(result) = c
                .send_request("contact.list", json!({"account_id": aid}))
                .await
            {
                if let Some(contacts) = result.get("contacts") {
                    if let Ok(list) = serde_json::from_value::<Vec<Contact>>(contacts.clone()) {
                        app.contacts = list;
                        app.rebuild_contact_filter();
                        app.fix_conv_types_from_contacts();
                        app.sort_conversations();
                    }
                }
            }
        }
    }

    loop {
        // 每帧绘制前：确保 selected_conversation 与 current_conversation_id 同步
        if app.view_mode == ViewMode::Chat {
            app.sync_selected_to_current();
        }
        // 每帧绘制前更新消息布局（视口高度、行高估算），供滚动逻辑使用
        {
            let term_size = terminal.size()?;
            let reply_h: u16 = if app.reply_to.is_some() { 2 } else { 0 };
            let content_lines = app.input_line_count().max(1);
            let visible_input = content_lines.min(app.input_max_lines) as u16;
            let input_h = visible_input + 2 + reply_h;
            app.update_msg_layout(term_size.height, input_h);
        }
        terminal.draw(|f| ui::render(f, &app, &theme))?;

        // 首帧渲染完毕后，msg_start_lines 已由渲染层填充，此时可精确滚动到第一条未读消息
        if app.scroll_to_unread_pending {
            if let Some(marker_idx) = app.unread_marker_index {
                app.selected_message = Some(marker_idx);
                app.ensure_selected_visible();
                app.selected_message = None;
            }
            app.scroll_to_unread_pending = false;
        }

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
                } else if app.qrcode_text.is_some() && key.code == KeyCode::Esc {
                    app.qrcode_text = None;
                    app.status_message = "二维码已关闭".to_string();
                } else if app.show_account_panel && key.code == KeyCode::Esc {
                    app.show_account_panel = false;
                } else if app.show_help {
                    app.show_help = false;
                } else {
                    handle_key(&mut app, key.code, key.modifiers, conn.as_ref()).await;
                }
            }
            AppEvent::Paste(text) => {
                // Bracketed Paste：整体插入，保留换行
                // 无论当前焦点，只要在 Chat 视图就插入（方便直接粘贴开始输入）
                if matches!(app.view_mode, ViewMode::Chat) {
                    if app.input_mode != InputMode::Editing {
                        app.input_mode = InputMode::Editing;
                        app.focus_pane = FocusPane::InputBox;
                    }
                    app.insert_str(&text);
                }
            }
            AppEvent::DaemonEvent(method, params) => {
                handle_daemon_event(&mut app, &method, params);
            }
            AppEvent::ReconnectTick => {
                if !app.connected {
                    if let Some(new_conn) = try_reconnect(&mut app, &config, &event_tx).await {
                        conn = Some(new_conn);
                        // 重连成功后重新加载账号信息和会话列表
                        if let Some(ref c) = conn {
                            if let Ok(result) = c.send_request("account.list", json!({})).await {
                                if let Some(accounts) = result.get("accounts").and_then(|v| v.as_array()) {
                                    if let Some(acc) = accounts.first() {
                                        app.account_id = acc.get("id").and_then(|v| v.as_str()).map(String::from);
                                        app.account_status = acc.get("status").and_then(|v| v.as_str()).unwrap_or("unknown").to_string();
                                        app.need_load_conversations = true;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            AppEvent::Tick => {
                // 主题切换
                if let Some(ref name) = app.pending_theme.take() {
                    if let Some(kind) = ThemeKind::from_str(name) {
                        theme = Theme::from_kind(&kind);
                        // 持久化保存主题名
                        TuiState { theme: kind.name().to_lowercase() }.save();
                    }
                }
                if app.need_load_conversations {
                    app.need_load_conversations = false;
                    if let Some(ref c) = conn {
                        if let Some(ref aid) = app.account_id.clone() {
                            if let Ok(result) = c
                                .send_request("conversation.list", json!({"account_id": aid}))
                                .await
                            {
                                if let Some(convs) = result.get("conversations") {
                                    if let Ok(list) = serde_json::from_value::<Vec<Conversation>>(convs.clone()) {
                                        app.conversations = list;
                                        app.sort_conversations();
                                        app.status_message = "就绪".to_string();
                                    }
                                }
                            }
                            if let Ok(r) = c
                                .send_request("contact.list", json!({"account_id": aid}))
                                .await
                            {
                                if let Some(contacts) = r.get("contacts") {
                                    if let Ok(list) = serde_json::from_value::<Vec<Contact>>(contacts.clone()) {
                                        app.contacts = list;
                                        app.rebuild_contact_filter();
                                        app.fix_conv_types_from_contacts();
                                        app.sort_conversations();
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

async fn try_reconnect(
    app: &mut App,
    config: &TuiConfig,
    event_tx: &mpsc::UnboundedSender<AppEvent>,
) -> Option<DaemonConnection> {
    match DaemonConnection::connect(&config.daemon_host, config.daemon_port).await {
        Ok((c, daemon_event_rx)) => {
            app.connected = true;
            app.reconnect_attempts = 0;
            app.status_message = "重新连接成功".to_string();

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

            // 重新加载会话和联系人
            if let Some(ref aid) = app.account_id.clone() {
                if let Ok(result) = c.send_request("conversation.list", json!({"account_id": aid})).await {
                    if let Some(convs) = result.get("conversations") {
                        if let Ok(list) = serde_json::from_value::<Vec<Conversation>>(convs.clone()) {
                            app.conversations = list;
                            app.sort_conversations();
                        }
                    }
                }
                if let Ok(r) = c.send_request("contact.list", json!({"account_id": aid})).await {
                    if let Some(contacts) = r.get("contacts") {
                        if let Ok(list) = serde_json::from_value::<Vec<Contact>>(contacts.clone()) {
                            app.contacts = list;
                            app.rebuild_contact_filter();
                            app.fix_conv_types_from_contacts();
                            app.sort_conversations();
                        }
                    }
                }
            }
            Some(c)
        }
        Err(_) => {
            app.reconnect_attempts += 1;
            app.status_message = format!("连接失败，重试中... ({})", app.reconnect_attempts);
            None
        }
    }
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
        ViewMode::AutoReply => {
            handle_key_auto_reply(app, code, modifiers, conn).await;
            return;
        }
        _ => {}
    }

    // F2/F3 全局响应（任意界面都可互相切换，必须在 Contacts/FriendRequests 分发之前）
    match code {
        KeyCode::F(2) => {
            if app.view_mode == ViewMode::Contacts {
                app.close_contacts();
            } else {
                save_current_draft(app, conn).await;
                app.open_contacts();
                load_contacts_filtered(app, conn).await;
            }
            return;
        }
        KeyCode::F(3) => {
            if app.view_mode == ViewMode::FriendRequests {
                app.close_friend_requests();
            } else {
                load_friend_requests(app, conn).await;
                app.open_friend_requests();
            }
            return;
        }
        _ => {}
    }

    // Contacts / FriendRequests 其他按键
    match &app.view_mode.clone() {
        ViewMode::Contacts => {
            handle_key_contacts(app, code, modifiers, conn).await;
            return;
        }
        ViewMode::FriendRequests => {
            handle_key_friend_requests(app, code, conn).await;
            return;
        }
        _ => {}
    }

    // Ctrl+数字：切换账号
    if modifiers.contains(KeyModifiers::CONTROL) {
        if let KeyCode::Char(c @ '1'..='5') = code {
            let idx = (c as u8 - b'1') as usize;
            if idx < app.account_list.len() {
                let (aid, nickname, _) = app.account_list[idx].clone();
                app.account_id = Some(aid);
                app.active_account_index = idx;
                app.need_load_conversations = true;
                app.status_message = format!("已切换到账号: {}", nickname);
            }
            return;
        }
    }

    // 命令模式
    if app.input_mode == InputMode::Command {
        handle_key_command(app, code, conn).await;
        return;
    }

    // Tab / Shift+Tab 三区块焦点切换（在 Normal 或 Editing+InputBox 时均响应）
    if app.view_mode == ViewMode::Chat || app.view_mode == ViewMode::Conversations {
        let allow_tab = app.input_mode == InputMode::Normal
            || app.focus_pane == FocusPane::InputBox;
        if allow_tab {
            if code == KeyCode::Tab {
                app.cycle_focus_forward();
                return;
            }
            if code == KeyCode::BackTab {
                app.cycle_focus_backward();
                return;
            }
        }
    }

    match (&app.view_mode.clone(), &app.input_mode.clone(), &app.focus_pane.clone()) {
        // ── 会话列表 ──────────────────────────────────────────────────────────
        (ViewMode::Conversations, InputMode::Normal, _)
        | (ViewMode::Chat, InputMode::Normal, FocusPane::ConversationList) => {
            handle_key_conv_list(app, code, modifiers, conn).await;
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

        // ── 输入框焦点 ──────────────────────────────────────────────────────
        (ViewMode::Chat, InputMode::Editing, FocusPane::InputBox)
        | (ViewMode::Chat, InputMode::Editing, _) => {
            handle_key_editing(app, code, modifiers, conn).await;
        }

        _ => {}
    }
}

async fn handle_key_conv_list(
    app: &mut App,
    code: KeyCode,
    modifiers: KeyModifiers,
    conn: Option<&DaemonConnection>,
) {
    match code {
        KeyCode::Char('q') if app.view_mode == ViewMode::Conversations => {
            app.running = false;
        }
        KeyCode::Esc if app.view_mode == ViewMode::Chat => app.close_chat(),
        KeyCode::Char('j') | KeyCode::Down => {
            app.move_conv_filtered_down();
            if app.view_mode == ViewMode::Chat {
                save_current_draft(app, conn).await;
                open_filtered_conversation(app, conn).await;
            }
        }
        KeyCode::Char('k') | KeyCode::Up => {
            app.move_conv_filtered_up();
            if app.view_mode == ViewMode::Chat {
                save_current_draft(app, conn).await;
                open_filtered_conversation(app, conn).await;
            }
        }
        // n：下一个未读会话（当前 Tab 筛选内，列表顺序向下后循环）
        KeyCode::Char('n') if modifiers == KeyModifiers::NONE => {
            if app.move_conv_filtered_next_unread() {
                if app.view_mode == ViewMode::Chat {
                    save_current_draft(app, conn).await;
                    open_filtered_conversation(app, conn).await;
                }
            } else {
                app.status_message = "当前列表下没有其它未读会话".to_string();
            }
        }
        KeyCode::PageDown => {
            let indices = app.filtered_conv_indices();
            if !indices.is_empty() {
                let cur_pos = indices.iter().position(|&i| i == app.selected_conversation).unwrap_or(0);
                let new_pos = (cur_pos + 10).min(indices.len() - 1);
                app.selected_conversation = indices[new_pos];
            }
            if app.view_mode == ViewMode::Chat {
                save_current_draft(app, conn).await;
                open_filtered_conversation(app, conn).await;
            }
        }
        KeyCode::PageUp => {
            let indices = app.filtered_conv_indices();
            if !indices.is_empty() {
                let cur_pos = indices.iter().position(|&i| i == app.selected_conversation).unwrap_or(0);
                let new_pos = cur_pos.saturating_sub(10);
                app.selected_conversation = indices[new_pos];
            }
            if app.view_mode == ViewMode::Chat {
                save_current_draft(app, conn).await;
                open_filtered_conversation(app, conn).await;
            }
        }
        KeyCode::Char('?') => app.show_help = true,
        KeyCode::Char('/') => {
            app.start_command();
        }
        // 1/2：切换会话列表过滤（私聊 / 公众号）
        KeyCode::Char('1') if modifiers == KeyModifiers::NONE => {
            app.conv_non_pinned_scroll.set(0);
            app.set_conv_filter(0);
        }
        KeyCode::Char('2') if modifiers == KeyModifiers::NONE => {
            app.conv_non_pinned_scroll.set(0);
            app.set_conv_filter(2);
        }
        // Ctrl+F：打开全局搜索框
        KeyCode::Char('f') if modifiers.contains(KeyModifiers::CONTROL) => {
            app.open_search(false);
        }
        // Ctrl+P：命令面板
        KeyCode::Char('p') if modifiers.contains(KeyModifiers::CONTROL) => {
            app.start_command();
        }
        KeyCode::F(2) => app.open_contacts(),
        // F3：好友请求
        KeyCode::F(3) => {
            load_friend_requests(app, conn).await;
            app.open_friend_requests();
        }
        // P：置顶/取消置顶（selected_conversation 已是全局下标，直接操作）
        KeyCode::Char('P') => {
            if let Some((id, pinned)) = app.toggle_pin_current() {
                pin_conversation(app, &id, pinned, conn).await;
            }
        }
        // M：静音/取消静音
        KeyCode::Char('M') => {
            if let Some((id, muted)) = app.toggle_mute_current() {
                mute_conversation(app, &id, muted, conn).await;
            }
        }
        // d：从列表中隐藏当前会话（不删消息，重启后恢复）
        KeyCode::Char('d') if modifiers == KeyModifiers::NONE => {
            app.hide_current_conv();
        }
        // D：彻底删除当前会话及全部聊天记录（不可恢复）
        KeyCode::Char('D') => {
            delete_conversation(app, conn).await;
        }
        KeyCode::Enter => {
            save_current_draft(app, conn).await;
            app.open_conversation();
            app.focus_pane = FocusPane::ConversationList;
            load_messages(app, conn).await;
            mark_read(app, conn).await;
            app.select_last_message();
        }
        _ => {}
    }
}

/// j/k 导航时在 Chat 视图里也即时打开当前会话
async fn open_filtered_conversation(app: &mut App, conn: Option<&DaemonConnection>) {
    app.open_conversation();
    app.focus_pane = FocusPane::ConversationList;
    load_messages(app, conn).await;
    mark_read(app, conn).await;
}

async fn handle_key_contacts(
    app: &mut App,
    code: KeyCode,
    modifiers: KeyModifiers,
    conn: Option<&DaemonConnection>,
) {
    // 备注编辑模式
    if app.editing_remark.is_some() {
        match code {
            KeyCode::Esc => { app.editing_remark = None; }
            KeyCode::Enter => {
                let remark = app.editing_remark.take().unwrap_or_default();
                save_remark(app, &remark, conn).await;
            }
            KeyCode::Backspace => {
                if let Some(ref mut s) = app.editing_remark { s.pop(); }
            }
            KeyCode::Char(c) if modifiers == KeyModifiers::NONE => {
                if let Some(ref mut s) = app.editing_remark { s.push(c); }
            }
            _ => {}
        }
        return;
    }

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
        // Ctrl+E：编辑备注名（无论焦点在列表还是详情，都触发；不占用字母过滤）
        (_, KeyCode::Char('e')) if modifiers.contains(KeyModifiers::CONTROL) => {
            let current_remark = app.selected_contact()
                .map(|c| c.remark_name.clone())
                .unwrap_or_default();
            app.editing_remark = Some(current_remark);
            app.contact_focus = ContactFocus::Detail;
        }
        // 1/2/3/4：分类过滤（全部/好友/群/公众号）
        // Ctrl+R：从微信重新同步通讯录并清理本地多余联系人/群
        (ContactFocus::List, KeyCode::Char('r')) if modifiers.contains(KeyModifiers::CONTROL) => {
            sync_contacts_from_wechat(app, conn).await;
        }
        (ContactFocus::List, KeyCode::Char('1')) => {
            app.contact_type_filter = String::new();
            app.contact_filter.clear();
            load_contacts_filtered(app, conn).await;
        }
        (ContactFocus::List, KeyCode::Char('2')) => {
            app.contact_type_filter = "friend".to_string();
            app.contact_filter.clear();
            load_contacts_filtered(app, conn).await;
        }
        (ContactFocus::List, KeyCode::Char('3')) => {
            app.contact_type_filter = "group".to_string();
            app.contact_filter.clear();
            load_contacts_filtered(app, conn).await;
        }
        (ContactFocus::List, KeyCode::Char('4')) => {
            app.contact_type_filter = "official".to_string();
            app.contact_filter.clear();
            load_contacts_filtered(app, conn).await;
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
            is_pinned: false,
            is_muted: false,
            last_sender_name: String::new(),
            last_is_from_self: false,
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
    modifiers: KeyModifiers,
    conn: Option<&DaemonConnection>,
) {
    // 群成员列表弹窗激活时，先拦截
    if app.show_group_members {
        match code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('G') => {
                app.show_group_members = false;
            }
            KeyCode::Char('j') | KeyCode::Down => {
                if app.group_member_scroll + 1 < app.group_member_list.len() {
                    app.group_member_scroll += 1;
                }
            }
            KeyCode::Char('k') | KeyCode::Up => {
                if app.group_member_scroll > 0 {
                    app.group_member_scroll -= 1;
                }
            }
            _ => {}
        }
        return;
    }

    match code {
        KeyCode::Esc => {
            if app.multi_select_mode {
                app.cancel_multi_select();
            } else if app.selected_message.is_some() {
                // 取消消息选中，退回到会话列表焦点
                app.deselect_message();
                app.focus_pane = FocusPane::ConversationList;
            } else {
                // 无选中：直接回会话列表焦点
                app.focus_pane = FocusPane::ConversationList;
            }
        }
        KeyCode::Char('q') => {
            // q 键保留原来的关闭聊天行为
            if app.multi_select_mode {
                app.cancel_multi_select();
            } else {
                save_current_draft(app, conn).await;
                app.close_chat();
            }
        }
        KeyCode::Char('i') | KeyCode::Enter if app.selected_message.is_none() => {
            app.input_mode = InputMode::Editing;
            app.focus_pane = FocusPane::InputBox;
        }
        KeyCode::Char('/') if app.selected_message.is_none() => {
            app.start_command();
        }
        KeyCode::Char('f') if modifiers.contains(KeyModifiers::CONTROL) && app.selected_message.is_none() => {
            app.open_search(app.current_conversation_id.is_some());
        }
        // Ctrl+P：命令面板
        KeyCode::Char('p') if modifiers.contains(KeyModifiers::CONTROL) => {
            app.start_command();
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
            // 滚到顶（scroll == 0）时触发加载更多
            if app.message_scroll == 0 && !app.loading_more && app.has_more_messages {
                load_more_messages(app, conn).await;
            }
        }
        KeyCode::PageDown => app.scroll_messages_down(),
        // Enter：多选模式下启动批量转发，普通模式下打开菜单
        KeyCode::Enter if app.selected_message.is_some() => {
            if app.multi_select_mode {
                app.start_multi_forward();
            } else {
                app.open_message_menu();
            }
        }
        // 空格：切换当前消息的多选状态
        KeyCode::Char(' ') if app.selected_message.is_some() => {
            app.toggle_multi_select();
        }
        // f：在多选模式下快速启动批量转发
        KeyCode::Char('f') if app.multi_select_mode => {
            app.start_multi_forward();
        }
        // n/N：搜索高亮后在消息间跳转
        KeyCode::Char('n') if !app.highlight_query.is_empty() => {
            search_next_in_messages(app, true);
        }
        KeyCode::Char('N') if !app.highlight_query.is_empty() => {
            search_next_in_messages(app, false);
        }
        // G：显示群成员列表
        KeyCode::Char('G') => load_group_members_full(app, conn).await,
        // I：显示会话统计信息
        KeyCode::Char('I') => load_conv_info(app, conn).await,
        // y：直接复制当前选中消息文本
        KeyCode::Char('y') if app.selected_message.is_some() => copy_message_text(app),
        // Ctrl+R：快速引用回复选中消息
        KeyCode::Char('r') if modifiers.contains(KeyModifiers::CONTROL) && app.selected_message.is_some() => {
            app.start_reply();
            app.input_mode = InputMode::Editing;
            app.focus_pane = FocusPane::InputBox;
        }
        // Ctrl+F：转发选中消息（有选中时转发，无选中时搜索）
        KeyCode::Char('f') if modifiers.contains(KeyModifiers::CONTROL) && app.selected_message.is_some() => {
            app.start_forward();
        }
        // o：打开媒体文件（图片/文件/视频）
        KeyCode::Char('o') => open_media(app),
        // p：播放语音
        KeyCode::Char('p') => play_voice(app),
        // r：重试失败消息
        KeyCode::Char('r') => retry_message(app, conn).await,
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
            // 输入框按 Esc：退出编辑，直接回到会话列表焦点
            app.input_mode = InputMode::Normal;
            app.focus_pane = FocusPane::ConversationList;
            app.cancel_reply();
        }
        // Shift+Enter / Alt+Enter / Ctrl+Enter 均作为换行
        KeyCode::Enter
            if modifiers.contains(KeyModifiers::SHIFT)
                || modifiers.contains(KeyModifiers::ALT)
                || modifiers.contains(KeyModifiers::CONTROL) =>
        {
            app.insert_newline();
        }
        // Ctrl+N：换行（SSH 双跳等不支持 Shift+Enter 的环境下的可靠换行键）
        KeyCode::Char('n') if modifiers.contains(KeyModifiers::CONTROL) => {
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
        KeyCode::Up => app.move_input_row_up(),
        KeyCode::Down => app.move_input_row_down(),
        KeyCode::Home => app.cursor_home(),
        KeyCode::End => app.cursor_end(),
        KeyCode::Char('u') if modifiers.contains(KeyModifiers::CONTROL) => {
            app.clear_input();
        }
        // @ 触发群成员选择器（仅群聊）
        KeyCode::Char('@') if app.is_group_chat() => {
            app.insert_char('@');
            if app.group_members.is_empty() {
                // 成员列表还没加载，先加载再打开
                load_group_members(app, conn).await;
            }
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
        // Tab / 向下箭：在建议列表中向下移动
        KeyCode::Tab | KeyCode::Down => {
            app.command_suggestion_down();
        }
        // Shift+Tab / 向上箭：在建议列表中向上移动
        KeyCode::BackTab | KeyCode::Up => {
            app.command_suggestion_up();
        }
        KeyCode::Enter => {
            // 如果有选中的建议且命令输入只有一个词（还没输参数），先补全命令名
            if app.command_suggestion_idx.is_some() {
                let suggestions = app.command_suggestions();
                let idx = app.command_suggestion_idx.unwrap();
                if idx < suggestions.len() {
                    let (name, hint, _) = suggestions[idx];
                    if hint.is_empty() {
                        // 无参数命令：直接执行
                        let cmd = name.to_string();
                        app.cancel_command();
                        execute_command(app, &cmd, conn).await;
                        return;
                    } else {
                        // 有参数命令：补全命令名，等用户继续输参数
                        app.apply_command_suggestion();
                        // 补全后在命令名后加空格
                        if !app.command_input.ends_with(' ') {
                            app.command_input.push(' ');
                        }
                        return;
                    }
                }
            }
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
    modifiers: KeyModifiers,
    conn: Option<&DaemonConnection>,
) {
    match code {
        KeyCode::Esc => app.close_search(),
        KeyCode::Enter if !app.search_query.is_empty() => {
            jump_to_search_result(app, conn).await;
        }
        KeyCode::Backspace => {
            app.search_query.pop();
            do_search(app, conn).await;
        }
        // Ctrl+S: 切换发送者过滤（输入发送者名字）
        KeyCode::Char('s') if modifiers.contains(KeyModifiers::CONTROL) => {
            if app.search_sender_filter.is_empty() {
                app.search_sender_filter = "self".to_string();
                app.status_message = "过滤: 只看自己发的".to_string();
            } else if app.search_sender_filter == "self" {
                app.search_sender_filter = "others".to_string();
                app.status_message = "过滤: 只看对方发的".to_string();
            } else {
                app.search_sender_filter.clear();
                app.status_message = "过滤: 全部".to_string();
            }
            do_search(app, conn).await;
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

async fn handle_key_friend_requests(
    app: &mut App,
    code: KeyCode,
    conn: Option<&DaemonConnection>,
) {
    match code {
        KeyCode::Esc | KeyCode::F(3) => app.close_friend_requests(),
        KeyCode::Char('k') | KeyCode::Up => app.friend_request_up(),
        KeyCode::Char('j') | KeyCode::Down => app.friend_request_down(),
        // a：同意
        KeyCode::Char('a') => agree_friend_request(app, conn).await,
        // d：拒绝
        KeyCode::Char('d') => reject_friend_request(app, conn).await,
        KeyCode::Char('?') => app.show_help = true,
        _ => {}
    }
}

async fn handle_key_auto_reply(
    app: &mut App,
    code: KeyCode,
    modifiers: KeyModifiers,
    conn: Option<&DaemonConnection>,
) {
    match code {
        KeyCode::Esc => app.close_auto_reply(),
        KeyCode::Char('k') | KeyCode::Up => app.auto_reply_up(),
        KeyCode::Char('j') | KeyCode::Down => app.auto_reply_down(),
        // Space / Enter：开关当前规则
        KeyCode::Char(' ') | KeyCode::Enter => toggle_auto_reply(app, conn).await,
        // d：删除当前规则
        KeyCode::Char('d') if modifiers == KeyModifiers::NONE => {
            delete_auto_reply(app, conn).await;
        }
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
        "login" => {
            do_login(app, if arg.is_empty() { "default" } else { arg }, conn).await;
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
            // /export [format] [date_from] [date_to]
            // e.g. /export json 2026-01-01 2026-03-01
            let parts: Vec<&str> = arg.split_whitespace().collect();
            let fmt = parts.first().copied().unwrap_or("json");
            let date_from = parts.get(1).copied().unwrap_or("");
            let date_to = parts.get(2).copied().unwrap_or("");
            do_export(app, fmt, date_from, date_to, conn).await;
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
        // /sendvideo <path>
        "sendvideo" | "sendvid" => {
            if arg.is_empty() {
                app.status_message = "用法: /sendvideo <视频路径>".to_string();
            } else {
                do_send_file(app, arg, "video", conn).await;
            }
        }
        // /invite <friend_id> - invite friend to current group
        "invite" => {
            do_invite(app, arg, conn).await;
        }
        // /file [message] - send to File Helper
        "file" | "fh" => {
            do_send_to_file_helper(app, arg, conn).await;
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
        // /theme dark|light|solarized|nord
        "theme" | "t" => {
            if arg.is_empty() {
                app.status_message = "可用主题: dark, light, solarized, nord".to_string();
            } else if ThemeKind::from_str(arg).is_some() {
                app.pending_theme = Some(arg.to_string());
                app.status_message = format!("已切换主题: {}", arg);
            } else {
                app.status_message = format!("未知主题: {}（可用: dark, light, solarized, nord）", arg);
            }
        }
        // /requests：打开好友请求面板
        "requests" | "req" => {
            load_friend_requests(app, conn).await;
            app.open_friend_requests();
        }
        // /autoreply list|add <pattern> <reply>|del <id>
        "autoreply" | "ar" => {
            let sub_parts: Vec<&str> = arg.splitn(3, ' ').collect();
            match sub_parts.first().copied().unwrap_or("list") {
                "list" | "" => {
                    load_auto_replies(app, conn).await;
                    app.open_auto_reply();
                }
                "add" => {
                    if sub_parts.len() >= 3 {
                        let pattern = sub_parts[1];
                        let reply = sub_parts[2];
                        add_auto_reply(app, pattern, reply, conn).await;
                    } else if sub_parts.len() == 2 {
                        // /autoreply add pattern reply 合在一起用空格分隔
                        let rest = sub_parts[1];
                        if let Some(mid) = rest.find(' ') {
                            let pattern = &rest[..mid];
                            let reply = &rest[mid+1..];
                            add_auto_reply(app, pattern, reply, conn).await;
                        } else {
                            app.status_message = "用法: /autoreply add <关键词> <回复内容>".to_string();
                        }
                    } else {
                        app.status_message = "用法: /autoreply add <关键词> <回复内容>".to_string();
                    }
                }
                "del" | "delete" | "rm" => {
                    if let Some(id_str) = sub_parts.get(1) {
                        if let Ok(id) = id_str.parse::<i64>() {
                            do_delete_auto_reply(app, id, conn).await;
                        } else {
                            app.status_message = "用法: /autoreply del <id>".to_string();
                        }
                    }
                }
                _ => {
                    app.status_message = "用法: /autoreply [list|add|del]".to_string();
                }
            }
        }
        // /account [list|add|switch <id>]
        "account" | "acc" => {
            handle_account_command(app, arg, conn).await;
        }
        // /dnd [on|off|22:00-07:00]
        "dnd" => {
            handle_dnd_command(app, arg, conn).await;
        }
        // /info：显示当前会话统计
        "info" | "i" => {
            load_conv_info(app, conn).await;
        }
        // /members：显示当前群成员列表
        "members" | "m" => {
            load_group_members_full(app, conn).await;
        }
        // /contacts [all|friend|group|official]  或 /contacts sync 从微信重拉通讯录并清理脏数据
        "contacts" | "c" => {
            if arg == "sync" {
                sync_contacts_from_wechat(app, conn).await;
                return;
            }
            let filter = match arg {
                "friend" | "f" => "friend",
                "group" | "g" => "group",
                "official" | "o" => "official",
                _ => "",
            };
            app.contact_type_filter = filter.to_string();
            app.view_mode = ViewMode::Contacts;
            app.contact_filter.clear();
            load_contacts_filtered(app, conn).await;
        }
        // /search <词>：全局搜索 (find 别名)
        "find" => {
            app.open_search(false);
            if !arg.is_empty() {
                for c in arg.chars() {
                    app.search_query.push(c);
                }
                do_search(app, conn).await;
            }
        }
        // /batch <content> - batch send to pinned conversations
        "batch" | "broadcast" => {
            do_batch_send(app, arg, conn).await;
        }
        // /accounts - show account panel
        "accounts" => {
            app.show_account_panel = !app.show_account_panel;
            if app.show_account_panel {
                load_account_list(app, conn).await;
            }
        }
        // /vim on|off
        "vim" => {
            match arg {
                "on" | "1" | "true" => {
                    app.vim_mode = true;
                    app.status_message = "Vim 模式已开启".to_string();
                }
                "off" | "0" | "false" => {
                    app.vim_mode = false;
                    app.status_message = "Vim 模式已关闭".to_string();
                }
                _ => {
                    app.status_message = format!("Vim 模式: {}", if app.vim_mode { "开启" } else { "关闭" });
                }
            }
        }
        // /pick - file picker (list files in cwd)
        "pick" | "picker" => {
            do_file_picker(app);
        }
        // /emoji [name] - send emoji text or list emojis
        "emoji" => {
            if let (Some(c), Some(aid)) = (conn, app.account_id.as_deref()) {
                if arg.is_empty() {
                    if let Ok(resp) = c.send_request("emoji.list", serde_json::json!({"account_id": aid})).await {
                        if let Some(emojis) = resp.get("emojis").and_then(|e| e.as_array()) {
                            let names: Vec<String> = emojis.iter().filter_map(|e| {
                                e.get("name").and_then(|n| n.as_str()).map(|s| s.to_string())
                            }).collect();
                            app.status_message = format!("可用表情: {}", names.join(", "));
                        }
                    }
                } else if let Some(cid) = app.current_conversation_id.clone() {
                    if let Ok(resp) = c.send_request("emoji.list", serde_json::json!({"account_id": aid})).await {
                        if let Some(emojis) = resp.get("emojis").and_then(|e| e.as_array()) {
                            let found = emojis.iter().find(|e| {
                                e.get("name").and_then(|n| n.as_str()).map(|s| s.eq_ignore_ascii_case(arg)).unwrap_or(false)
                            });
                            if let Some(emoji) = found {
                                if let Some(text) = emoji.get("text").and_then(|t| t.as_str()) {
                                    let _ = c.send_request("message.send_text", serde_json::json!({
                                        "account_id": aid,
                                        "conversation_id": cid,
                                        "content": text
                                    })).await;
                                    app.status_message = format!("已发送表情: {}", arg);
                                }
                            } else {
                                app.status_message = format!("未找到表情: {}", arg);
                            }
                        }
                    }
                }
            }
        }
        // /delete - 删除当前会话及全部聊天记录（不可恢复）
        "delete" | "del" => {
            delete_conversation(app, conn).await;
        }
        // /creategroup <topic> - create a new group
        "creategroup" => {
            if arg.is_empty() {
                app.status_message = "用法: /creategroup <群名>".to_string();
            } else {
                app.status_message = format!("创建群聊需通过API: group.create topic={}", arg);
            }
        }
        _ => {
            // 未知命令：把整个输入当搜索词进行全局搜索
            let query = if arg.is_empty() {
                name.to_string()
            } else {
                format!("{} {}", name, arg)
            };
            app.open_search(false);
            for c in query.chars() {
                app.search_query.push(c);
            }
            do_search(app, conn).await;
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

    let method = match kind {
        "image" => "message.send_image",
        "video" => "message.send_video",
        _ => "message.send_file",
    };
    let kind_label = match kind {
        "image" => "图片",
        "video" => "视频",
        _ => "文件",
    };
    app.status_message = format!("正在发送{}...", kind_label);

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
                reply_to_id: 0,
                reply_to_content: String::new(),
                reply_to_sender: String::new(),
                extra_data: String::new(),
                is_at: false,
                send_status: Some(SendStatus::Sent),
            };
            app.messages.push(placeholder);
            app.message_scroll = MSG_SCROLL_BOTTOM;
            app.status_message = format!("已发送: {}", filename);
        }
        Err(e) => {
            app.status_message = format!("发送失败: {}", e);
        }
    }
}

async fn do_export(app: &mut App, format: &str, date_from: &str, date_to: &str, conn: Option<&DaemonConnection>) {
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

    let range_hint = if !date_from.is_empty() || !date_to.is_empty() {
        format!(" ({} ~ {})", if date_from.is_empty() { "..." } else { date_from }, if date_to.is_empty() { "..." } else { date_to })
    } else {
        String::new()
    };
    app.status_message = format!("正在导出 {}{}...", fmt.to_uppercase(), range_hint);

    let mut req_body = json!({
        "account_id": aid,
        "conversation_id": cid,
        "format": fmt,
    });
    if !date_from.is_empty() {
        req_body["date_from"] = json!(date_from);
    }
    if !date_to.is_empty() {
        req_body["date_to"] = json!(date_to);
    }

    match c
        .send_request("message.export", req_body)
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
        "复制文本" => copy_message_text(app),
        "复制链接" => copy_article_link(app),
        "打开链接" => open_article_link(app),
        "引用回复" => app.start_reply(),
        "转发消息" => app.start_forward(),
        "撤回消息" => revoke_message(app, conn).await,
        _ => {}
    }
}

fn copy_message_text(app: &mut App) {
    if let Some(idx) = app.selected_message {
        if let Some(msg) = app.messages.get(idx) {
            let text = msg.content.clone();
            app.close_menu();
            crate::clipboard::write_to_clipboard(&text);
        }
    }
}

fn copy_article_link(app: &mut App) {
    if let Some(idx) = app.selected_message {
        if let Some(msg) = app.messages.get(idx) {
            if let Ok(extra) = serde_json::from_str::<serde_json::Value>(&msg.extra_data) {
                if let Some(url) = extra.get("article_url").and_then(|v| v.as_str()) {
                    let url = url.to_string();
                    app.close_menu();
                    crate::clipboard::write_to_clipboard(&url);
                }
            }
        }
    }
}

fn open_article_link(app: &mut App) {
    if let Some(idx) = app.selected_message {
        if let Some(msg) = app.messages.get(idx) {
            if let Ok(extra) = serde_json::from_str::<serde_json::Value>(&msg.extra_data) {
                if let Some(url) = extra.get("article_url").and_then(|v| v.as_str()) {
                    let url = url.to_string();
                    app.close_menu();
                    let _ = std::process::Command::new("open").arg(&url).spawn();
                }
            }
        }
    }
}

// ─── 搜索 ──────────────────────────────────────────────────────────────────────

async fn do_search(app: &mut App, conn: Option<&DaemonConnection>) {
    let (Some(c), Some(aid)) = (conn, app.account_id.as_deref()) else {
        return;
    };
    if app.search_query.is_empty() {
        app.search_results.clear();
        app.search_conv_results.clear();
        return;
    }

    let sender_id = match app.search_sender_filter.as_str() {
        "self" => "mock_self",
        "others" => "",
        _ => "",
    };

    // ── 联系人/会话名称搜索（本地过滤，全局搜索时有效）──────────────────────────
    if !app.search_in_conversation {
        let q = app.search_query.to_lowercase();

        // 先搜会话列表
        let mut conv_results: Vec<Conversation> = app
            .conversations
            .iter()
            .filter(|conv| conv.display_name.to_lowercase().contains(&q))
            .cloned()
            .collect();

        // 再搜联系人，把没有对应会话的联系人也加进来
        let existing_ids: std::collections::HashSet<String> =
            conv_results.iter().map(|c| c.id.clone()).collect();
        for contact in &app.contacts {
            if existing_ids.contains(&contact.id) {
                continue;
            }
            let name = if !contact.remark_name.is_empty() {
                &contact.remark_name
            } else {
                &contact.nickname
            };
            if name.to_lowercase().contains(&q)
                || contact.username.to_lowercase().contains(&q)
            {
                // 构造一个虚拟会话对象用于展示和跳转
                conv_results.push(Conversation {
                    id: contact.id.clone(),
                    display_name: name.clone(),
                    conv_type: "private".to_string(),
                    last_message: String::new(),
                    last_message_at: String::new(),
                    unread_count: 0,
                    is_pinned: false,
                    is_muted: false,
                    draft: String::new(),
                    last_sender_name: String::new(),
                    last_is_from_self: false,
                });
            }
        }

        app.search_conv_results = conv_results;
    } else {
        app.search_conv_results.clear();
    }

    // ── 消息全文搜索 ──────────────────────────────────────────────────────────────
    let mut params = if app.search_in_conversation {
        if let Some(ref cid) = app.current_conversation_id {
            json!({
                "account_id": aid,
                "conversation_id": cid,
                "query": app.search_query,
                "limit": 100,
            })
        } else {
            json!({"account_id": aid, "query": app.search_query, "limit": 100})
        }
    } else {
        json!({"account_id": aid, "query": app.search_query, "limit": 100})
    };

    if !sender_id.is_empty() {
        params["sender_id"] = json!(sender_id);
    }

    match c.send_request("message.search", params).await {
        Ok(result) => {
            if let Some(msgs) = result.get("messages") {
                if let Ok(mut list) = serde_json::from_value::<Vec<Message>>(msgs.clone()) {
                    if app.search_sender_filter == "others" {
                        list.retain(|m| !m.is_from_self);
                    }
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
    let n_conv = app.search_conv_results.len();
    let idx = app.search_selected;

    // 选中的是联系人/会话结果
    if idx < n_conv {
        let target_conv = app.search_conv_results[idx].clone();
        let conv_id = target_conv.id.clone();
        app.close_search();

        // 如果会话列表里还没有这个联系人（刚加的好友），先插入虚拟会话
        if !app.conversations.iter().any(|c| c.id == conv_id) {
            app.conversations.push(target_conv);
            app.sort_conversations();
        }
        if let Some(pos) = app.conversations.iter().position(|c| c.id == conv_id) {
            app.selected_conversation = pos;
        }
        save_current_draft(app, conn).await;
        app.open_conversation();
        load_messages(app, conn).await;
        mark_read(app, conn).await;
        return;
    }

    // 选中的是消息结果（偏移掉联系人数量）
    if let Some(msg) = app.search_results.get(idx - n_conv).cloned() {
        let cid = msg.conversation_id.clone();
        // 保存搜索词用于高亮
        app.highlight_query = app.search_query.clone();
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
    let target_conv = match app.conversations.get(app.forward_selected) {
        Some(c) => c.id.clone(),
        None => return,
    };
    let target_name = app.conversations
        .get(app.forward_selected)
        .map(|c| c.display_name.clone())
        .unwrap_or_else(|| "目标会话".to_string());

    app.view_mode = ViewMode::Chat;
    // 确保焦点回到消息列表，避免 view_mode 和 focus_pane 不一致
    app.focus_pane = crate::app::FocusPane::MessageList;

    let (Some(c), Some(aid)) = (conn, app.account_id.as_deref()) else {
        app.status_message = "未连接".to_string();
        return;
    };

    // 只有文本和文章类型可以转发（媒体消息 content 是 XML，无法作为文本转发）
    let can_forward = |m: &crate::app::Message| -> bool {
        matches!(m.msg_type.as_str(), "text" | "article") && !m.content.is_empty()
    };

    // 收集待转发的消息列表：批量优先，否则单条
    let msgs: Vec<String> = if !app.forward_messages.is_empty() {
        app.forward_messages
            .drain(..)
            .filter(|m| can_forward(m))
            .map(|m| m.content.clone())
            .collect()
    } else if let Some(msg) = app.forward_message.take() {
        if !can_forward(&msg) {
            app.status_message = "该类型消息不支持转发".to_string();
            app.view_mode = crate::app::ViewMode::Chat;
            return;
        }
        vec![msg.content.clone()]
    } else {
        return;
    };

    if msgs.is_empty() {
        app.status_message = "没有可转发的消息".to_string();
        return;
    }

    let total = msgs.len();
    if total > 1 {
        app.status_message = format!("正在转发 {} 条消息...", total);
    } else {
        app.status_message = "正在转发...".to_string();
    }

    let mut ok_count = 0usize;
    let mut last_content = String::new();
    let mut last_now = String::new();

    for content in &msgs {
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
            Ok(result) => {
                let msg_id = result.get("message_id").and_then(|v| v.as_i64()).unwrap_or(0);
                let now = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%:z").to_string();

                if app.current_conversation_id.as_deref() == Some(target_conv.as_str()) {
                    app.messages.push(Message {
                        id: msg_id,
                        conversation_id: target_conv.clone(),
                        sender_id: "mock_self".to_string(),
                        sender_name: "我".to_string(),
                        msg_type: "text".to_string(),
                        content: content.clone(),
                        is_from_self: true,
                        is_revoked: false,
                        original_content: String::new(),
                        created_at: now.clone(),
                        reply_to_id: 0,
                        reply_to_content: String::new(),
                        reply_to_sender: String::new(),
                        extra_data: String::new(),
                        is_at: false,
                        send_status: Some(SendStatus::Sent),
                    });
                    app.message_scroll = MSG_SCROLL_BOTTOM;
                }

                last_content = content.clone();
                last_now = now;
                ok_count += 1;
            }
            Err(e) => {
                app.status_message = format!("转发失败: {}", e);
                return;
            }
        }
    }

    // 更新内存里目标会话的 last_message
    if !last_content.is_empty() {
        if let Some(conv) = app.conversations.iter_mut().find(|c| c.id == target_conv) {
            conv.last_message = last_content;
            conv.last_message_at = last_now;
        }
    }

    if ok_count == 1 {
        app.status_message = format!("已转发到 {}", target_name);
    } else {
        app.status_message = format!("已转发 {} 条消息到 {}", ok_count, target_name);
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

    // 本地更新未读数，并清除分割线（已读完）
    if let Some(conv) = app
        .conversations
        .iter_mut()
        .find(|c| c.id == cid)
    {
        conv.unread_count = 0;
    }
    // 分割线保留显示，不立刻清除——用户需要看到哪些是新消息
    // 切换会话时会自动重置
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

/// 过滤掉无效的空占位消息（微信系统回执产生的 text 类型空内容消息）
fn filter_placeholder_messages(messages: Vec<crate::app::Message>) -> Vec<crate::app::Message> {
    messages.into_iter().filter(|m| {
        // text 类型且内容为空：是微信转账/表情包等操作产生的系统回执占位，跳过
        !(m.msg_type == "text" && m.content.is_empty() && m.original_content.is_empty())
    }).collect()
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
                "limit": PAGE_SIZE,
            }),
        )
        .await
    {
        Ok(result) => {
            if let Some(msgs) = result.get("messages") {
                if let Ok(mut list) = serde_json::from_value::<Vec<Message>>(msgs.clone()) {
                    app.has_more_messages = list.len() as i64 >= PAGE_SIZE;
                    // daemon 返回 ORDER BY id DESC，翻转为时间正序（旧→新）
                    list.reverse();
                    let list = filter_placeholder_messages(list);
                    let total = list.len();
                    app.messages = list;
                    app.message_scroll = MSG_SCROLL_BOTTOM;

                    // 计算未读分割线位置：消息列表末尾倒数 unread_count 条是未读的
                    let uc = app.unread_marker_count as usize;
                    if uc > 0 && uc < total {
                        let marker_idx = total - uc;
                        app.unread_marker_index = Some(marker_idx);
                        // 首帧渲染后由主循环执行精确滚动（此时 msg_start_lines 还是空的，无法立即计算）
                        app.scroll_to_unread_pending = true;
                    } else {
                        app.unread_marker_index = None;
                        app.scroll_to_unread_pending = false;
                    }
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
                    let mut older = filter_placeholder_messages(older);
                    let prev_count = app.messages.len();
                    older.extend(app.messages.drain(..));
                    app.messages = older;
                    // 保持滚动位置：新消息插入顶部，选中索引和行滚动偏移
                    let added = app.messages.len() - prev_count;
                    if let Some(ref mut sel) = app.selected_message {
                        *sel += added;
                    }
                    // 行滚动偏移相应增加（每条消息估 3 行）
                    if app.message_scroll < MSG_SCROLL_BOTTOM {
                        app.message_scroll = app.message_scroll.saturating_add(added * 3);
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

// ─── 置顶 / 静音 ───────────────────────────────────────────────────────────────

async fn pin_conversation(
    app: &mut App,
    conv_id: &str,
    pinned: bool,
    conn: Option<&DaemonConnection>,
) {
    let (Some(c), Some(aid)) = (conn, app.account_id.as_deref()) else { return };
    let _ = c.send_request(
        "conversation.pin",
        json!({"account_id": aid, "conversation_id": conv_id, "pinned": pinned}),
    ).await;
    app.status_message = if pinned { "已置顶".to_string() } else { "已取消置顶".to_string() };
}

async fn mute_conversation(
    app: &mut App,
    conv_id: &str,
    muted: bool,
    conn: Option<&DaemonConnection>,
) {
    let (Some(c), Some(aid)) = (conn, app.account_id.as_deref()) else { return };
    let _ = c.send_request(
        "conversation.mute",
        json!({"account_id": aid, "conversation_id": conv_id, "muted": muted}),
    ).await;
    app.status_message = if muted { "已静音".to_string() } else { "已取消静音".to_string() };
}

// ─── 删除会话 ──────────────────────────────────────────────────────────────────

async fn delete_conversation(app: &mut App, conn: Option<&DaemonConnection>) {
    let cid = match app.current_conversation_id.clone()
        .or_else(|| app.conversations.get(app.selected_conversation).map(|c| c.id.clone()))
    {
        Some(id) => id,
        None => {
            app.status_message = "没有选中的会话".to_string();
            return;
        }
    };
    let (Some(c), Some(aid)) = (conn, app.account_id.as_deref()) else {
        app.status_message = "未连接 daemon".to_string();
        return;
    };
    let display = app.conversations.iter()
        .find(|cv| cv.id == cid)
        .map(|cv| cv.display_name.clone())
        .unwrap_or_else(|| cid.clone());

    match c.send_request(
        "conversation.delete",
        json!({"account_id": aid, "conversation_id": cid}),
    ).await {
        Ok(_) => {
            // 从内存列表里移除
            app.conversations.retain(|cv| cv.id != cid);
            // 若当前聊天就是被删的会话，退出聊天视图
            if app.current_conversation_id.as_deref() == Some(&cid) {
                app.close_chat();
                app.messages.clear();
                app.current_conversation_id = None;
            }
            // 修正 selected_conversation 边界
            if app.selected_conversation >= app.conversations.len() && !app.conversations.is_empty() {
                app.selected_conversation = app.conversations.len() - 1;
            }
            app.status_message = format!("已删除「{}」及全部聊天记录", display);
        }
        Err(e) => {
            app.status_message = format!("删除失败: {}", e);
        }
    }
}

// ─── 消息重试 ──────────────────────────────────────────────────────────────────

async fn retry_message(app: &mut App, conn: Option<&DaemonConnection>) {
    let Some(idx) = app.selected_message else {
        app.status_message = "请先选中一条失败消息".to_string();
        return;
    };
    let (msg_id, conv_id, content) = match app.messages.get(idx) {
        Some(m) if m.send_status == Some(SendStatus::Failed) => {
            (m.id, m.conversation_id.clone(), m.content.clone())
        }
        Some(_) => {
            app.status_message = "该消息未失败，无需重试".to_string();
            return;
        }
        None => return,
    };

    let (Some(c), Some(aid)) = (conn, app.account_id.as_deref()) else { return };

    // 先更新本地状态
    if let Some(m) = app.messages.get_mut(idx) {
        m.send_status = Some(SendStatus::Sending);
    }

    match c.send_request(
        "message.retry",
        json!({"account_id": aid, "message_id": msg_id}),
    ).await {
        Ok(_) => {
            if let Some(m) = app.messages.get_mut(idx) {
                m.send_status = Some(SendStatus::Sent);
            }
            app.status_message = "重发成功".to_string();
        }
        Err(_) => {
            // 失败时重发整条内容
            if let Some(m) = app.messages.get_mut(idx) {
                m.send_status = Some(SendStatus::Failed);
            }
            let _ = c.send_request(
                "message.send_text",
                json!({"account_id": aid, "conversation_id": conv_id, "content": content}),
            ).await;
            app.status_message = "已重新发送".to_string();
        }
    }
}

// ─── 好友请求 ──────────────────────────────────────────────────────────────────

async fn save_remark(app: &mut App, remark: &str, conn: Option<&DaemonConnection>) {
    let contact_id = match app.selected_contact().map(|c| c.id.clone()) {
        Some(id) => id,
        None => return,
    };
    let (Some(c), Some(aid)) = (conn, app.account_id.clone()) else { return };
    match c.send_request(
        "contact.set_remark",
        json!({"account_id": aid, "contact_id": contact_id, "remark": remark}),
    ).await {
        Ok(_) => {
            // 本地更新
            if let Some(idx) = app.contacts.iter().position(|c| c.id == contact_id) {
                app.contacts[idx].remark_name = remark.to_string();
            }
            app.rebuild_contact_filter();
            app.status_message = if remark.is_empty() {
                "备注已清除".to_string()
            } else {
                format!("备注已设置为: {}", remark)
            };
        }
        Err(e) => app.status_message = format!("设置备注失败: {}", e),
    }
}

async fn load_friend_requests(app: &mut App, conn: Option<&DaemonConnection>) {
    let (Some(c), Some(aid)) = (conn, app.account_id.as_deref()) else { return };
    if let Ok(result) = c.send_request(
        "friend_request.list",
        json!({"account_id": aid}),
    ).await {
        if let Some(reqs) = result.get("requests") {
            if let Ok(list) = serde_json::from_value::<Vec<FriendRequest>>(reqs.clone()) {
                app.friend_requests = list;
                app.update_pending_count();
            }
        }
    }
}

async fn agree_friend_request(app: &mut App, conn: Option<&DaemonConnection>) {
    let req_id = match app.selected_friend_request().map(|r| r.id) {
        Some(id) => id,
        None => return,
    };
    let from_name = app.selected_friend_request()
        .map(|r| r.from_name.clone())
        .unwrap_or_default();

    let (Some(c), Some(aid)) = (conn, app.account_id.clone()) else { return };
    match c.send_request(
        "friend_request.agree",
        json!({"account_id": aid, "request_id": req_id}),
    ).await {
        Ok(_) => {
            if let Some(r) = app.friend_requests.get_mut(app.friend_request_selected) {
                r.status = "agreed".to_string();
            }
            app.update_pending_count();
            app.status_message = format!("已同意 {} 的好友请求", from_name);
            // 刷新联系人
            if let Ok(result) = c.send_request("contact.list", json!({"account_id": aid})).await {
                if let Some(contacts) = result.get("contacts") {
                    if let Ok(list) = serde_json::from_value::<Vec<Contact>>(contacts.clone()) {
                        app.contacts = list;
                        app.rebuild_contact_filter();
                    }
                }
            }
        }
        Err(e) => app.status_message = format!("操作失败: {}", e),
    }
}

async fn reject_friend_request(app: &mut App, conn: Option<&DaemonConnection>) {
    let req_id = match app.selected_friend_request().map(|r| r.id) {
        Some(id) => id,
        None => return,
    };
    let from_name = app.selected_friend_request()
        .map(|r| r.from_name.clone())
        .unwrap_or_default();

    let (Some(c), Some(aid)) = (conn, app.account_id.as_deref()) else { return };
    match c.send_request(
        "friend_request.reject",
        json!({"account_id": aid, "request_id": req_id}),
    ).await {
        Ok(_) => {
            if let Some(r) = app.friend_requests.get_mut(app.friend_request_selected) {
                r.status = "rejected".to_string();
            }
            app.update_pending_count();
            app.status_message = format!("已拒绝 {} 的好友请求", from_name);
        }
        Err(e) => app.status_message = format!("操作失败: {}", e),
    }
}

// ─── 自动回复 ──────────────────────────────────────────────────────────────────

async fn load_auto_replies(app: &mut App, conn: Option<&DaemonConnection>) {
    let (Some(c), Some(aid)) = (conn, app.account_id.as_deref()) else { return };
    if let Ok(result) = c.send_request("auto_reply.list", json!({"account_id": aid})).await {
        if let Some(rules) = result.get("rules") {
            if let Ok(list) = serde_json::from_value::<Vec<AutoReplyRule>>(rules.clone()) {
                app.auto_reply_rules = list;
            }
        }
    }
}

async fn add_auto_reply(
    app: &mut App,
    pattern: &str,
    reply: &str,
    conn: Option<&DaemonConnection>,
) {
    let (Some(c), Some(aid)) = (conn, app.account_id.as_deref()) else { return };
    match c.send_request(
        "auto_reply.add",
        json!({"account_id": aid, "pattern": pattern, "reply": reply}),
    ).await {
        Ok(_) => {
            app.status_message = format!("已添加规则: {} → {}", pattern, reply);
            load_auto_replies(app, conn).await;
        }
        Err(e) => app.status_message = format!("添加失败: {}", e),
    }
}

async fn toggle_auto_reply(app: &mut App, conn: Option<&DaemonConnection>) {
    let (rule_id, enabled) = match app.auto_reply_rules.get(app.auto_reply_selected) {
        Some(r) => (r.id, !r.enabled),
        None => return,
    };
    let (Some(c), Some(aid)) = (conn, app.account_id.as_deref()) else { return };
    let _ = c.send_request(
        "auto_reply.toggle",
        json!({"account_id": aid, "id": rule_id, "enabled": enabled}),
    ).await;
    if let Some(r) = app.auto_reply_rules.get_mut(app.auto_reply_selected) {
        r.enabled = enabled;
    }
    app.status_message = if enabled { "规则已启用".to_string() } else { "规则已禁用".to_string() };
}

async fn delete_auto_reply(app: &mut App, conn: Option<&DaemonConnection>) {
    let rule_id = match app.auto_reply_rules.get(app.auto_reply_selected).map(|r| r.id) {
        Some(id) => id,
        None => return,
    };
    do_delete_auto_reply(app, rule_id, conn).await;
}

async fn do_delete_auto_reply(app: &mut App, id: i64, conn: Option<&DaemonConnection>) {
    let (Some(c), Some(aid)) = (conn, app.account_id.as_deref()) else { return };
    let _ = c.send_request("auto_reply.delete", json!({"account_id": aid, "id": id})).await;
    app.auto_reply_rules.retain(|r| r.id != id);
    if app.auto_reply_selected >= app.auto_reply_rules.len() && app.auto_reply_selected > 0 {
        app.auto_reply_selected -= 1;
    }
    app.status_message = format!("已删除规则 #{}", id);
}

/// 打开媒体文件（图片/视频/文件）
fn search_next_in_messages(app: &mut App, forward: bool) {
    if app.messages.is_empty() || app.highlight_query.is_empty() {
        return;
    }
    let query = app.highlight_query.to_lowercase();
    let current = app.selected_message.unwrap_or(0);
    let len = app.messages.len();

    if forward {
        for offset in 1..len {
            let idx = (current + offset) % len;
            if app.messages[idx].content.to_lowercase().contains(&query) {
                app.selected_message = Some(idx);
                app.status_message = format!("n: 跳转到 #{}", idx + 1);
                return;
            }
        }
    } else {
        for offset in 1..len {
            let idx = (current + len - offset) % len;
            if app.messages[idx].content.to_lowercase().contains(&query) {
                app.selected_message = Some(idx);
                app.status_message = format!("N: 跳转到 #{}", idx + 1);
                return;
            }
        }
    }
    app.status_message = "没有更多匹配".to_string();
}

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
    let reply_to_id = app.reply_to.as_ref().map(|m| m.id).unwrap_or(0);
    let reply_to_sender = app.reply_to.as_ref().map(|m| m.sender_name.clone()).unwrap_or_default();
    let reply_to_content = app.reply_to.as_ref().map(|m| m.content.clone()).unwrap_or_default();

    // 构造发往微信的实际内容：有引用时在正文前拼上「发件人: 引用内容」
    let wire_content = if reply_to_id != 0 && !reply_to_content.is_empty() {
        // 引用内容截断，避免太长
        let quoted: String = reply_to_content.chars().take(60).collect();
        let quoted = if quoted.len() < reply_to_content.chars().count() {
            format!("{}…", quoted)
        } else {
            quoted
        };
        format!("「{}：{}」\n{}", reply_to_sender, quoted, content_owned)
    } else {
        content_owned.clone()
    };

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
        reply_to_id,
        reply_to_content,
        reply_to_sender,
        extra_data: String::new(),
        is_at: false,
        send_status: Some(SendStatus::Sending),
    };
    app.messages.push(temp_msg);
    app.message_scroll = MSG_SCROLL_BOTTOM;
    app.reply_to = None;

    match c
        .send_request(
            "message.send_text",
            json!({
                "account_id": aid,
                "conversation_id": cid_owned,
                "content": wire_content,
                "reply_to_id": if reply_to_id != 0 { reply_to_id } else { 0_i64 },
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
/// 从 URL 生成 QR 码的 Unicode 字符画（使用半高块字符 ▀▄█ 实现紧凑渲染）
fn generate_qrcode_text(url: &str) -> Option<String> {
    use qrcode::QrCode;
    let code = QrCode::new(url.as_bytes()).ok()?;
    let modules = code.to_colors();
    let width = code.width();
    let mut result = String::new();

    // 每两行一组，使用半高块字符
    let rows: Vec<&[qrcode::Color]> = modules.chunks(width).collect();
    let mut y = 0;
    while y < rows.len() {
        for x in 0..width {
            let top = rows[y][x];
            let bottom = if y + 1 < rows.len() {
                rows[y + 1][x]
            } else {
                qrcode::Color::Light
            };
            match (top, bottom) {
                (qrcode::Color::Dark, qrcode::Color::Dark) => result.push('█'),
                (qrcode::Color::Dark, qrcode::Color::Light) => result.push('▀'),
                (qrcode::Color::Light, qrcode::Color::Dark) => result.push('▄'),
                (qrcode::Color::Light, qrcode::Color::Light) => result.push(' '),
            }
        }
        result.push('\n');
        y += 2;
    }
    Some(result)
}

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
                    // 过滤空占位消息
                    if msg.msg_type == "text" && msg.content.is_empty() && msg.original_content.is_empty() {
                        return;
                    }
                    // 桌面通知：不是自己发的消息，且当前不在该会话时通知
                    if app.notifications_enabled && !msg.is_from_self {
                        let is_current = app
                            .current_conversation_id
                            .as_deref()
                            .map(|id| id == msg.conversation_id)
                            .unwrap_or(false);
                        let is_muted = app.conversations.iter()
                            .find(|c| c.id == msg.conversation_id)
                            .map(|c| c.is_muted)
                            .unwrap_or(false);
                        let in_dnd = is_in_dnd(app.dnd_enabled, &app.dnd_start, &app.dnd_end);
                        if !is_current && !is_muted && !in_dnd {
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
                match status {
                    "online" => {
                        app.qrcode_text = None;
                        if let Some(aid) = params.get("account_id").and_then(|v| v.as_str()) {
                            app.account_id = Some(aid.to_string());
                        }
                        app.conversations.clear();
                        app.messages.clear();
                        app.contacts.clear();
                        app.current_conversation_id = None;
                        app.current_conversation_name.clear();
                        app.selected_conversation = 0;
                        app.view_mode = ViewMode::Conversations;
                        app.status_message = "已登录".to_string();
                        app.need_load_conversations = true;
                    }
                    "reconnecting" => {
                        app.status_message = "会话断开，正在自动重连...".to_string();
                    }
                    "offline" => {
                        app.status_message = "已离线".to_string();
                    }
                    "login_failed" => {
                        if let Some(err) = params.get("error").and_then(|v| v.as_str()) {
                            app.status_message = format!("登录失败: {}", err);
                        } else {
                            app.status_message = "登录失败".to_string();
                        }
                    }
                    _ => {}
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
        "event.friend_request" => {
            if let Some(req_val) = params.get("request") {
                if let Ok(req) = serde_json::from_value::<FriendRequest>(req_val.clone()) {
                    let name = req.from_name.clone();
                    app.friend_requests.insert(0, req);
                    app.update_pending_count();
                    let msg = format!("{} 请求加你为好友（F3 查看）", name);
                    send_desktop_notification("新好友请求", &msg);
                    app.status_message = msg;
                }
            }
        }
        "event.message_revoked" => {
            let msg_id = params.get("message_id").and_then(|v| v.as_i64()).unwrap_or(0);
            let conv_id = params.get("conversation_id").and_then(|v| v.as_str()).unwrap_or("");
            if msg_id > 0 {
                // 如果正在查看该会话，更新消息状态
                let is_current = app.current_conversation_id.as_deref()
                    .map(|id| id == conv_id)
                    .unwrap_or(false);
                if is_current {
                    if let Some(msg) = app.messages.iter_mut().find(|m| m.id == msg_id) {
                        if !msg.is_revoked {
                            msg.original_content = msg.content.clone();
                        }
                        msg.is_revoked = true;
                        msg.content = String::new();
                    }
                }
            }
        }
        "event.login_qrcode" => {
            if let Some(aid) = params.get("account_id").and_then(|v| v.as_str()) {
                if app.account_id.is_none() {
                    app.account_id = Some(aid.to_string());
                }
            }
            if let Some(url) = params.get("qrcode_url").and_then(|v| v.as_str()) {
                app.qrcode_text = generate_qrcode_text(url);
                app.qrcode_status = "waiting".to_string();
                app.status_message = "请用微信扫描二维码登录（Esc 关闭）".to_string();
            }
        }
        "event.login_scanned" => {
            app.qrcode_status = "scanned".to_string();
            app.status_message = "已扫码，请在手机上点击「登录」".to_string();
        }
        "event.login_confirmed" => {
            app.qrcode_status = "confirmed".to_string();
            app.qrcode_text = None;
            app.status_message = "登录确认中...".to_string();
        }
        "_disconnected" => {
            app.connected = false;
            app.reconnect_attempts = 1;
            app.status_message = "与daemon断开，正在重连...".to_string();
        }
        _ => {}
    }
}

// ─── 会话统计 ──────────────────────────────────────────────────────────────────

async fn handle_account_command(app: &mut App, arg: &str, conn: Option<&DaemonConnection>) {
    let Some(c) = conn else {
        app.status_message = "未连接".to_string();
        return;
    };
    let sub_parts: Vec<&str> = arg.splitn(2, ' ').collect();
    match sub_parts.first().copied().unwrap_or("list") {
        "list" | "" => {
            match c.send_request("account.list", json!({})).await {
                Ok(result) => {
                    if let Some(accounts) = result.get("accounts").and_then(|v| v.as_array()) {
                        app.account_list = accounts
                            .iter()
                            .filter_map(|a| {
                                let id = a["id"].as_str()?.to_string();
                                let nickname = a["nickname"].as_str().unwrap_or("").to_string();
                                let status = a["status"].as_str().unwrap_or("offline").to_string();
                                Some((id, nickname, status))
                            })
                            .collect();
                        let list_str: Vec<String> = app
                            .account_list
                            .iter()
                            .enumerate()
                            .map(|(i, (id, nick, status))| {
                                let current = if Some(id.as_str()) == app.account_id.as_deref() { "→" } else { " " };
                                format!("{}Ctrl+{} {} ({}) [{}]", current, i + 1, nick, id, status)
                            })
                            .collect();
                        app.status_message = if list_str.is_empty() {
                            "暂无账号".to_string()
                        } else {
                            format!("账号: {}", list_str.join(" │ "))
                        };
                    }
                }
                Err(e) => {
                    app.status_message = format!("获取账号列表失败: {}", e);
                }
            }
        }
        "add" | "login" => {
            let name = sub_parts.get(1).copied().unwrap_or("default");
            match c
                .send_request("account.login", json!({"name": name}))
                .await
            {
                Ok(result) => {
                    if let Some(aid) = result.get("account_id").and_then(|v| v.as_str()) {
                        app.status_message = format!("新账号登录中: {}", aid);
                    }
                }
                Err(e) => {
                    app.status_message = format!("登录失败: {}", e);
                }
            }
        }
        "switch" => {
            if let Some(aid) = sub_parts.get(1) {
                if let Some(pos) = app.account_list.iter().position(|a| a.0 == *aid) {
                    let (id, nickname, _) = app.account_list[pos].clone();
                    app.account_id = Some(id);
                    app.active_account_index = pos;
                    app.need_load_conversations = true;
                    app.status_message = format!("已切换到: {}", nickname);
                } else {
                    app.status_message = format!("未找到账号: {}", aid);
                }
            } else {
                app.status_message = "用法: /account switch <account_id>".to_string();
            }
        }
        _ => {
            app.status_message = "用法: /account [list|add|switch <id>]".to_string();
        }
    }
}

async fn handle_dnd_command(app: &mut App, arg: &str, conn: Option<&DaemonConnection>) {
    let (Some(c), Some(aid)) = (conn, app.account_id.as_deref()) else {
        app.status_message = "未连接".to_string();
        return;
    };
    match arg {
        "on" | "1" => {
            app.dnd_enabled = true;
            let _ = c.send_request("dnd.set", json!({"account_id": aid, "enabled": true})).await;
            app.status_message = format!("免打扰已开启（{}-{}）", app.dnd_start, app.dnd_end);
        }
        "off" | "0" => {
            app.dnd_enabled = false;
            let _ = c.send_request("dnd.set", json!({"account_id": aid, "enabled": false})).await;
            app.status_message = "免打扰已关闭".to_string();
        }
        "" | "status" => {
            if let Ok(result) = c.send_request("dnd.get", json!({"account_id": aid})).await {
                app.dnd_enabled = result["enabled"].as_bool().unwrap_or(false);
                app.dnd_start = result["start_time"].as_str().unwrap_or("23:00").to_string();
                app.dnd_end = result["end_time"].as_str().unwrap_or("07:00").to_string();
                let status = if app.dnd_enabled { "开启" } else { "关闭" };
                app.status_message = format!("免打扰: {} （{}-{}）", status, app.dnd_start, app.dnd_end);
            }
        }
        _ => {
            // 尝试解析时间范围，如 "22:00-07:00"
            if let Some((start, end)) = arg.split_once('-') {
                let start = start.trim();
                let end = end.trim();
                app.dnd_start = start.to_string();
                app.dnd_end = end.to_string();
                app.dnd_enabled = true;
                let _ = c.send_request("dnd.set", json!({
                    "account_id": aid,
                    "enabled": true,
                    "start_time": start,
                    "end_time": end,
                })).await;
                app.status_message = format!("免打扰已设置: {}-{}", start, end);
            } else {
                app.status_message = "用法: /dnd [on|off|HH:MM-HH:MM]".to_string();
            }
        }
    }
}

async fn load_conv_info(app: &mut App, conn: Option<&DaemonConnection>) {
    let (Some(c), Some(aid), Some(cid)) = (
        conn,
        app.account_id.as_deref(),
        app.current_conversation_id.as_deref(),
    ) else {
        app.status_message = "请先打开一个会话".to_string();
        return;
    };
    match c
        .send_request(
            "conversation.info",
            json!({"account_id": aid, "conversation_id": cid}),
        )
        .await
    {
        Ok(result) => {
            let info = ConvInfo {
                total: result["total"].as_i64().unwrap_or(0),
                from_self: result["from_self"].as_i64().unwrap_or(0),
                from_others: result["from_others"].as_i64().unwrap_or(0),
                first_at: result["first_at"].as_str().unwrap_or("").to_string(),
                last_at: result["last_at"].as_str().unwrap_or("").to_string(),
                sender_count: result["sender_count"].as_i64().unwrap_or(0),
            };
            let first_display = if info.first_at.len() >= 10 {
                info.first_at[..10].to_string()
            } else {
                info.first_at.clone()
            };
            let msg = format!(
                "共 {} 条消息（我: {} 对方: {}），{}人参与，首条: {}",
                info.total, info.from_self, info.from_others,
                info.sender_count, first_display,
            );
            app.conv_info = Some(info);
            app.status_message = msg;
        }
        Err(e) => {
            app.status_message = format!("获取统计失败: {}", e);
        }
    }
}

// ─── 群成员完整列表 ────────────────────────────────────────────────────────────

async fn load_group_members_full(app: &mut App, conn: Option<&DaemonConnection>) {
    let (Some(c), Some(aid), Some(cid)) = (
        conn,
        app.account_id.as_deref(),
        app.current_conversation_id.as_deref(),
    ) else {
        app.status_message = "请先打开一个群会话".to_string();
        return;
    };
    match c
        .send_request(
            "contact.group_members_full",
            json!({"account_id": aid, "conversation_id": cid}),
        )
        .await
    {
        Ok(result) => {
            if let Some(members_val) = result.get("members") {
                if let Ok(members) =
                    serde_json::from_value::<Vec<GroupMember>>(members_val.clone())
                {
                    let count = members.len();
                    app.group_member_list = members;
                    app.group_member_scroll = 0;
                    app.show_group_members = true;
                    app.status_message = format!("群成员：共 {} 人（Esc 关闭）", count);
                }
            }
        }
        Err(e) => {
            app.status_message = format!("获取群成员失败: {}", e);
        }
    }
}

// ─── 联系人分类加载 ────────────────────────────────────────────────────────────

async fn sync_contacts_from_wechat(app: &mut App, conn: Option<&DaemonConnection>) {
    let (Some(c), Some(aid)) = (conn, app.account_id.as_deref()) else {
        app.status_message = "未连接".to_string();
        return;
    };
    app.status_message = "正在从微信同步通讯录…".to_string();
    match c
        .send_request("contact.sync", json!({"account_id": aid}))
        .await
    {
        Ok(_) => {
            app.status_message = "通讯录已同步并清理".to_string();
            load_contacts_filtered(app, conn).await;
            app.need_load_conversations = true;
        }
        Err(e) => {
            app.status_message = format!("通讯录同步失败: {}", e);
        }
    }
}

async fn load_contacts_filtered(app: &mut App, conn: Option<&DaemonConnection>) {
    let (Some(c), Some(aid)) = (conn, app.account_id.as_deref()) else {
        return;
    };
    match c
        .send_request("contact.list", json!({"account_id": aid}))
        .await
    {
        Ok(result) => {
            if let Some(arr) = result["contacts"].as_array() {
                let mut contacts: Vec<Contact> = arr
                    .iter()
                    .filter_map(|v| serde_json::from_value::<Contact>(v.clone()).ok())
                    .collect();

                if !app.contact_type_filter.is_empty() {
                    let filter = app.contact_type_filter.clone();
                    contacts.retain(|c| c.contact_type == filter);
                }
                // 按显示名排序
                contacts.sort_by(|a, b| {
                    let na = if a.remark_name.is_empty() { &a.nickname } else { &a.remark_name };
                    let nb = if b.remark_name.is_empty() { &b.nickname } else { &b.remark_name };
                    na.cmp(nb)
                });
                app.contacts = contacts;
                app.contact_selected = 0;
                app.contact_filtered = (0..app.contacts.len()).collect();
            }
        }
        Err(e) => {
            app.status_message = format!("加载联系人失败: {}", e);
        }
    }
}

// ─── 登录 ───────────────────────────────────────────────────────────────────────

async fn do_login(app: &mut App, name: &str, conn: Option<&DaemonConnection>) {
    let Some(c) = conn else {
        app.status_message = "未连接到 daemon".to_string();
        return;
    };
    app.status_message = "正在发起登录...".to_string();
    match c
        .send_request("account.login", json!({"name": name}))
        .await
    {
        Ok(result) => {
            app.account_id = result
                .get("account_id")
                .and_then(|v| v.as_str())
                .map(String::from);
            if let Some(url) = result.get("qrcode_url").and_then(|v| v.as_str()) {
                if !url.is_empty() {
                    app.qrcode_text = generate_qrcode_text(url);
                    app.qrcode_status = "waiting".to_string();
                    app.status_message = "请用微信扫描二维码登录（Esc 关闭）".to_string();
                } else {
                    app.status_message = "正在登录（免扫码）...".to_string();
                }
            } else {
                app.status_message = "正在登录...".to_string();
            }
        }
        Err(e) => {
            app.status_message = format!("登录失败: {}", e);
        }
    }
}

// ─── 邀请入群 ───────────────────────────────────────────────────────────────────

async fn do_invite(app: &mut App, arg: &str, conn: Option<&DaemonConnection>) {
    if arg.is_empty() {
        app.status_message = "用法: /invite <好友ID>".to_string();
        return;
    }
    let (Some(c), Some(aid), Some(cid)) = (
        conn,
        app.account_id.as_deref(),
        app.current_conversation_id.as_deref(),
    ) else {
        app.status_message = "请先打开一个群会话".to_string();
        return;
    };
    let friend_ids: Vec<&str> = arg.split_whitespace().collect();
    match c
        .send_request(
            "group.invite",
            json!({
                "account_id": aid,
                "group_id": cid,
                "friend_ids": friend_ids,
            }),
        )
        .await
    {
        Ok(_) => {
            app.status_message = format!("已邀请 {} 人入群", friend_ids.len());
        }
        Err(e) => {
            app.status_message = format!("邀请失败: {}", e);
        }
    }
}

// ─── 文件传输助手 ───────────────────────────────────────────────────────────────

async fn do_send_to_file_helper(app: &mut App, arg: &str, conn: Option<&DaemonConnection>) {
    let (Some(c), Some(aid)) = (conn, app.account_id.as_deref()) else {
        app.status_message = "未连接".to_string();
        return;
    };
    if arg.is_empty() {
        // 切换到文件传输助手会话
        let fh_id = "filehelper";
        if !app.conversations.iter().any(|cv| cv.id == fh_id) {
            app.conversations.insert(0, Conversation {
                id: fh_id.to_string(),
                display_name: "文件传输助手".to_string(),
                conv_type: "private".to_string(),
                last_message: String::new(),
                last_message_at: String::new(),
                unread_count: 0,
                draft: String::new(),
                is_pinned: true,
                is_muted: false,
                last_sender_name: String::new(),
                last_is_from_self: false,
            });
        }
        if let Some(pos) = app.conversations.iter().position(|cv| cv.id == fh_id) {
            app.selected_conversation = pos;
            save_current_draft(app, conn).await;
            app.open_conversation();
            load_messages(app, conn).await;
        }
        return;
    }
    match c
        .send_request(
            "message.send_text",
            json!({
                "account_id": aid,
                "conversation_id": "filehelper",
                "content": arg,
            }),
        )
        .await
    {
        Ok(_) => {
            app.status_message = format!("已发送到文件传输助手: {}", &arg[..arg.len().min(30)]);
        }
        Err(e) => {
            app.status_message = format!("发送失败: {}", e);
        }
    }
}

// ─── 批量群发 ───────────────────────────────────────────────────────────────────

async fn do_batch_send(app: &mut App, arg: &str, conn: Option<&DaemonConnection>) {
    if arg.is_empty() {
        app.status_message = "用法: /batch <消息内容> （将发送到所有置顶会话）".to_string();
        return;
    }
    let (Some(c), Some(aid)) = (conn, app.account_id.as_deref()) else {
        app.status_message = "未连接".to_string();
        return;
    };
    let target_ids: Vec<String> = app.conversations.iter()
        .filter(|cv| cv.is_pinned)
        .map(|cv| cv.id.clone())
        .collect();
    if target_ids.is_empty() {
        app.status_message = "没有置顶会话，请先置顶要群发的会话".to_string();
        return;
    }
    app.status_message = format!("正在群发到 {} 个会话...", target_ids.len());
    match c
        .send_request(
            "message.batch_send",
            json!({
                "account_id": aid,
                "conversation_ids": target_ids,
                "content": arg,
                "msg_type": "text",
            }),
        )
        .await
    {
        Ok(result) => {
            let ok = result.get("success_count").and_then(|v| v.as_i64()).unwrap_or(0);
            let fail = result.get("fail_count").and_then(|v| v.as_i64()).unwrap_or(0);
            app.status_message = format!("群发完成: 成功 {} / 失败 {}", ok, fail);
        }
        Err(e) => {
            app.status_message = format!("群发失败: {}", e);
        }
    }
}

// ─── 账号列表加载 ───────────────────────────────────────────────────────────────

async fn load_account_list(app: &mut App, conn: Option<&DaemonConnection>) {
    let Some(c) = conn else { return; };
    match c.send_request("account.list", json!({})).await {
        Ok(result) => {
            if let Some(accounts) = result.get("accounts").and_then(|v| v.as_array()) {
                app.account_list = accounts.iter().filter_map(|a| {
                    let id = a.get("id")?.as_str()?.to_string();
                    let nickname = a.get("nickname").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let status = a.get("status").and_then(|v| v.as_str()).unwrap_or("offline").to_string();
                    Some((id, nickname, status))
                }).collect();
            }
        }
        Err(e) => {
            app.status_message = format!("加载账号失败: {}", e);
        }
    }
}

// ─── 文件选择器（简易版，列出当前目录文件）─────────────────────────────────────

fn do_file_picker(app: &mut App) {
    let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let mut entries: Vec<String> = Vec::new();
    if let Ok(dir) = std::fs::read_dir(&cwd) {
        for entry in dir.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') { continue; }
            let path = entry.path();
            if path.is_file() {
                entries.push(path.to_string_lossy().to_string());
            }
        }
    }
    entries.sort();
    if entries.is_empty() {
        app.status_message = "当前目录没有可选文件".to_string();
    } else {
        let list = entries.iter()
            .take(20)
            .enumerate()
            .map(|(i, f)| format!("{}. {}", i + 1, f))
            .collect::<Vec<_>>()
            .join(" | ");
        app.status_message = format!("文件列表: {} (用 /sendimg 或 /sendfile <路径> 发送)", list);
    }
}
