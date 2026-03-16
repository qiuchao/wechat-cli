mod chat;
mod contacts;
mod conversations;
mod friend_requests;
mod auto_reply;

use crate::app::{App, ContactFocus, FocusPane, InputMode, MessageAction, ViewMode};
use crate::theme::Theme;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph};
use ratatui::Frame;

pub fn render(frame: &mut Frame, app: &App, theme: &Theme) {
    let area = frame.area();

    frame.render_widget(
        Block::default().style(Style::default().bg(theme.bg)),
        area,
    );

    let outer = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .split(area);

    render_title_bar(frame, outer[0], app, theme);

    let content = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(30), Constraint::Percentage(70)])
        .split(outer[1]);

    match app.view_mode {
        ViewMode::Contacts => contacts::render(frame, outer[1], app, theme),
        ViewMode::FriendRequests => friend_requests::render(frame, outer[1], app, theme),
        ViewMode::AutoReply => auto_reply::render(frame, outer[1], app, theme),
        _ => {
            conversations::render(frame, content[0], app, theme);
            chat::render(frame, content[1], app, theme);
        }
    }

    render_status_bar(frame, outer[2], app, theme);

    // 搜索、转发弹窗（最上层，好友视图下不显示）
    match &app.view_mode {
        ViewMode::Search => render_search_overlay(frame, area, app, theme),
        ViewMode::ForwardPicker => render_forward_overlay(frame, area, app, theme),
        _ => {}
    }
    // contacts 视图独占整个 outer[1]，不需要额外弹窗

    // 命令输入浮层
    if app.input_mode == InputMode::Command {
        render_command_overlay(frame, area, app, theme);
    }

    if app.show_help {
        render_help(frame, area, theme);
    }

    // 二维码登录弹窗
    if app.qrcode_text.is_some() {
        render_qrcode_overlay(frame, area, app, theme);
    }
}

fn render_title_bar(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let status_icon = if app.connected { "●" } else { "○" };
    let status_color = if app.connected {
        theme.status_online
    } else {
        theme.status_offline
    };
    let account_label = if app.account_status == "online" {
        "在线"
    } else {
        &app.account_status
    };

    let is_contacts = app.view_mode == ViewMode::Contacts;

    let tab_conv = if !is_contacts {
        Span::styled(
            " 💬 会话 ",
            Style::default()
                .fg(theme.bg)
                .bg(theme.title)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(" 💬 会话 ", Style::default().fg(theme.dim))
    };

    let tab_contacts = if is_contacts {
        Span::styled(
            " 👥 好友 ",
            Style::default()
                .fg(theme.bg)
                .bg(theme.title)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(" 👥 好友 ", Style::default().fg(theme.dim))
    };

    // 好友请求 badge
    let req_badge = if app.pending_friend_requests > 0 {
        Span::styled(
            format!(" 🔔{} ", app.pending_friend_requests),
            Style::default().fg(Color::Rgb(243, 139, 168)).add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled("", Style::default())
    };

    let line = Line::from(vec![
        Span::styled(" WeChat ", Style::default().fg(theme.title).add_modifier(Modifier::BOLD)),
        Span::styled("│ ", Style::default().fg(theme.border)),
        tab_conv,
        Span::styled(" ", Style::default()),
        tab_contacts,
        Span::styled("  │ ", Style::default().fg(theme.border)),
        req_badge,
        Span::styled(format!("{} ", status_icon), Style::default().fg(status_color)),
        Span::styled(account_label.to_string(), Style::default().fg(theme.fg)),
        Span::styled(
            format!("  F2 好友  F3 请求  /theme {}", theme.kind.name().to_lowercase()),
            Style::default().fg(theme.dim),
        ),
        if app.dnd_enabled {
            Span::styled(
                format!("  🌙 DND {}-{}", app.dnd_start, app.dnd_end),
                Style::default().fg(Color::Rgb(243, 139, 168)),
            )
        } else {
            Span::styled("", Style::default())
        },
    ]);

    frame.render_widget(
        Paragraph::new(line).style(Style::default().bg(theme.bg)),
        area,
    );
}

fn render_status_bar(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let contact_hint = if app.editing_remark.is_some() {
        "输入备注名 │ Enter 保存 │ Esc 取消"
    } else {
        match &app.contact_focus {
            ContactFocus::List => "j/k 导航 │ 1全部 2好友 3群 4公众号 │ 输入筛选 │ Enter 发起会话 │ Tab 切换",
            ContactFocus::Detail => "Enter 发起会话 │ r 设置备注 │ Tab 切换 │ F2/Esc 返回",
        }
    };
    let hints = match (&app.view_mode, &app.input_mode, &app.focus_pane, &app.message_action) {
        (ViewMode::Contacts, _, _, _) => contact_hint,
        (ViewMode::FriendRequests, _, _, _) =>
            "j/k 导航 │ a 同意 │ d 拒绝 │ F3/Esc 返回",
        (ViewMode::AutoReply, _, _, _) =>
            "j/k 导航 │ Space 启用/禁用 │ d 删除 │ Esc 返回",
        (ViewMode::Conversations, _, _, _) =>
            "j/k 导航 │ Enter 打开 │ P 置顶 │ M 静音 │ F2 好友 │ F3 请求 │ / 搜索 │ q 退出",
        (ViewMode::Chat, InputMode::Normal, FocusPane::ConversationList, _) =>
            "Tab 切换面板 │ P 置顶 │ M 静音 │ F2 好友 │ Esc 返回",
        (ViewMode::Chat, InputMode::Normal, FocusPane::MessageList, MessageAction::None)
            if app.selected_message.is_some() =>
            "j/k 选消息 │ Enter 菜单 │ o 打开 │ r 重试 │ G 群成员 │ I 统计 │ Esc 取消选中",
        (ViewMode::Chat, InputMode::Normal, FocusPane::MessageList, MessageAction::Menu(_)) =>
            "j/k 移动 │ Enter 确认 │ Esc 关闭菜单",
        (ViewMode::Chat, InputMode::Normal, FocusPane::MessageList, _) if !app.highlight_query.is_empty() =>
            "n/N 搜索跳转 │ j/k 选消息 │ i 输入 │ G 群成员 │ I 统计 │ Esc 返回",
        (ViewMode::Chat, InputMode::Normal, FocusPane::MessageList, _) =>
            "Tab 切换 │ j/k 选消息 │ i 输入 │ G 群成员 │ I 统计 │ o 打开 │ Esc 返回",
        (ViewMode::Chat, InputMode::Editing, _, _) =>
            "Enter 发送 │ Shift+Enter 换行 │ @ 提及 │ Ctrl+I 图片 │ Ctrl+A 文件 │ Esc 取消",
        (ViewMode::Search, _, _, _) =>
            "输入搜索词 │ j/k 选结果 │ Enter 跳转 │ Ctrl+S 切换发送者过滤 │ Esc 关闭",
        (ViewMode::ForwardPicker, _, _, _) =>
            "j/k 选会话 │ Enter 确认转发 │ Esc 取消",
        _ => "",
    };

    let line = Line::from(vec![
        Span::styled(
            format!(" {} ", app.status_message),
            Style::default().fg(theme.fg),
        ),
        Span::styled("│ ", Style::default().fg(theme.border)),
        Span::styled(hints, Style::default().fg(theme.dim)),
    ]);

    frame.render_widget(
        Paragraph::new(line).style(Style::default().bg(theme.bg)),
        area,
    );
}

fn render_search_overlay(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let popup = centered_rect(70, 80, area);
    frame.render_widget(Clear, popup);

    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(0)])
        .split(popup);

    // 搜索输入框
    let scope = if app.search_in_conversation { "会话内" } else { "全局" };
    let sender_hint = match app.search_sender_filter.as_str() {
        "self" => " 只看自己",
        "others" => " 只看对方",
        _ => "",
    };
    let input_block = Block::default()
        .title(format!(" 搜索 ({}){} │ Ctrl+S 切换过滤 ", scope, sender_hint))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.title))
        .style(Style::default().bg(theme.bg));

    let input_text = Paragraph::new(Line::from(vec![
        Span::styled(
            app.search_query.clone(),
            Style::default().fg(theme.input_fg),
        ),
        Span::styled("█", Style::default().fg(theme.title)),
    ]))
    .block(input_block);
    frame.render_widget(input_text, layout[0]);

    // 搜索结果列表
    let result_block = Block::default()
        .title(format!(" 结果 ({}) ", app.search_results.len()))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.bg));

    if app.search_results.is_empty() {
        let empty = if app.search_query.is_empty() {
            "输入关键词开始搜索..."
        } else {
            "未找到相关消息"
        };
        frame.render_widget(
            Paragraph::new(empty)
                .block(result_block)
                .style(Style::default().fg(theme.dim))
                .alignment(Alignment::Center),
            layout[1],
        );
        return;
    }

    let inner_w = layout[1].width.saturating_sub(4) as usize;
    let items: Vec<ListItem> = app
        .search_results
        .iter()
        .map(|msg| {
            let conv_name = app
                .conversations
                .iter()
                .find(|c| c.id == msg.conversation_id)
                .map(|c| c.display_name.as_str())
                .unwrap_or(&msg.conversation_id);
            let sender = if msg.is_from_self {
                "我".to_string()
            } else {
                msg.sender_name.clone()
            };
            let preview = truncate_str(&msg.content, inner_w.saturating_sub(conv_name.len() + 4));
            let line1 = Line::from(vec![
                Span::styled(
                    conv_name.to_string(),
                    Style::default().fg(theme.title).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!(" · {}", sender),
                    Style::default().fg(theme.dim),
                ),
            ]);
            let line2 = Line::from(Span::styled(
                preview,
                Style::default().fg(theme.fg),
            ));
            ListItem::new(ratatui::text::Text::from(vec![line1, line2]))
        })
        .collect();

    let list = List::new(items)
        .block(result_block)
        .highlight_style(Style::default().bg(theme.selected_bg))
        .highlight_symbol("▸ ");

    let mut state = ListState::default();
    state.select(Some(app.search_selected));
    frame.render_stateful_widget(list, layout[1], &mut state);
}

fn render_forward_overlay(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let popup = centered_rect(50, 70, area);
    frame.render_widget(Clear, popup);

    // 预览转发内容
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(0)])
        .split(popup);

    let preview = app
        .forward_message
        .as_ref()
        .map(|m| m.content.lines().next().unwrap_or("").to_string())
        .unwrap_or_default();

    let preview_block = Block::default()
        .title(" 转发消息 ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.title))
        .style(Style::default().bg(theme.bg));
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            truncate_str(&preview, layout[0].width.saturating_sub(4) as usize),
            Style::default().fg(theme.dim),
        )))
        .block(preview_block),
        layout[0],
    );

    // 会话选择列表
    let conv_block = Block::default()
        .title(" 选择目标会话 ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.bg));

    let items: Vec<ListItem> = app
        .conversations
        .iter()
        .map(|c| {
            ListItem::new(Line::from(Span::raw(c.display_name.clone())))
        })
        .collect();

    let list = List::new(items)
        .block(conv_block)
        .highlight_style(Style::default().bg(theme.selected_bg))
        .highlight_symbol("▸ ");

    let mut state = ListState::default();
    state.select(Some(app.forward_selected));
    frame.render_stateful_widget(list, layout[1], &mut state);
}

fn render_command_overlay(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let height = 3u16;
    let width = area.width.min(60);
    let x = (area.width.saturating_sub(width)) / 2;
    let y = area.height.saturating_sub(height + 2);
    let popup = Rect { x, y, width, height };

    frame.render_widget(Clear, popup);

    let block = Block::default()
        .title(" 命令 ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.title))
        .style(Style::default().bg(theme.bg));

    let line = Line::from(vec![
        Span::styled("/", Style::default().fg(theme.title).add_modifier(Modifier::BOLD)),
        Span::styled(
            app.command_input.clone(),
            Style::default().fg(theme.input_fg),
        ),
        Span::styled("█", Style::default().fg(theme.title)),
    ]);

    frame.render_widget(Paragraph::new(line).block(block), popup);
}

fn render_help(frame: &mut Frame, area: Rect, theme: &Theme) {
    let help_text = vec![
        Line::from(Span::styled(
            "全局导航",
            Style::default().fg(theme.title).add_modifier(Modifier::BOLD),
        )),
        Line::from("  F2          会话 ↔ 好友列表切换"),
        Line::from("  F3          好友请求列表"),
        Line::from("  q / Ctrl+C  退出程序"),
        Line::from(""),
        Line::from(Span::styled(
            "会话列表",
            Style::default().fg(theme.title).add_modifier(Modifier::BOLD),
        )),
        Line::from("  j / ↓       下一个会话"),
        Line::from("  k / ↑       上一个会话"),
        Line::from("  Enter       打开会话（自动保存草稿）"),
        Line::from("  P           置顶/取消置顶"),
        Line::from("  M           静音/取消静音"),
        Line::from("  /           全局搜索消息"),
        Line::from(""),
        Line::from(Span::styled(
            "好友列表",
            Style::default().fg(theme.title).add_modifier(Modifier::BOLD),
        )),
        Line::from("  j/k         导航好友"),
        Line::from("  1           显示全部联系人"),
        Line::from("  2           只显示好友"),
        Line::from("  3           只显示群聊"),
        Line::from("  4           只显示公众号"),
        Line::from("  输入字母     即时筛选好友"),
        Line::from("  Backspace   删除筛选词"),
        Line::from("  Tab         切换列表/详情焦点"),
        Line::from("  Enter       发起与该好友的会话"),
        Line::from("  r           设置好友备注"),
        Line::from("  F2 / Esc    返回会话界面"),
        Line::from(""),
        Line::from(Span::styled(
            "消息列表（Tab 切换焦点）",
            Style::default().fg(theme.title).add_modifier(Modifier::BOLD),
        )),
        Line::from("  Tab         切换面板焦点"),
        Line::from("  j/k / ↑↓   选中上/下一条消息"),
        Line::from("  PageUp/Dn   整页滚动"),
        Line::from("  Enter       打开操作菜单"),
        Line::from("  /           会话内搜索"),
        Line::from("  i           开始输入"),
        Line::from("  Esc         取消选中 / 返回"),
        Line::from(""),
        Line::from(Span::styled(
            "操作菜单",
            Style::default().fg(theme.title).add_modifier(Modifier::BOLD),
        )),
        Line::from("  引用回复    进入输入并引用消息"),
        Line::from("  转发消息    弹出会话选择器转发"),
        Line::from("  撤回消息    撤回自己发出的消息"),
        Line::from(""),
        Line::from(Span::styled(
            "输入模式",
            Style::default().fg(theme.title).add_modifier(Modifier::BOLD),
        )),
        Line::from("  Enter        发送消息"),
        Line::from("  Shift+Enter  换行（多行输入）"),
        Line::from("  @            群聊中弹出成员选择器"),
        Line::from("  Ctrl+I       发送图片（输入路径）"),
        Line::from("  Ctrl+A       发送文件（输入路径）"),
        Line::from("  /            空输入时进入命令模式"),
        Line::from("  Esc          取消（清除引用）"),
        Line::from("  Ctrl+U       清空输入"),
        Line::from(""),
        Line::from(Span::styled(
            "消息选中状态",
            Style::default().fg(theme.title).add_modifier(Modifier::BOLD),
        )),
        Line::from("  o            打开图片/视频/文件"),
        Line::from("  p            播放语音消息"),
        Line::from("  r            重试失败消息"),
        Line::from("  n            搜索高亮后跳转下一个"),
        Line::from("  N            搜索高亮后跳转上一个"),
        Line::from("  G            查看群成员列表（群聊）"),
        Line::from("  I            查看会话统计信息"),
        Line::from(""),
        Line::from(Span::styled(
            "命令（/ 前缀）",
            Style::default().fg(theme.title).add_modifier(Modifier::BOLD),
        )),
        Line::from("  /search <词>   搜索消息"),
        Line::from("  /info           查看当前会话统计"),
        Line::from("  /members        查看群成员列表"),
        Line::from("  /contacts [f|g] 打开联系人（可指定分类）"),
        Line::from("  /export json   导出聊天记录（JSON）"),
        Line::from("  /export html   导出聊天记录（HTML）"),
        Line::from("  /export csv    导出聊天记录（CSV）"),
        Line::from("  /sendimg <路径> 发送图片"),
        Line::from("  /sendfile <路径> 发送文件"),
        Line::from("  /theme dark|light|solarized|nord 切换主题"),
        Line::from("  /notify on|off          开关桌面通知"),
        Line::from("  /requests               好友请求列表"),
        Line::from("  /autoreply list         自动回复规则列表"),
        Line::from("  /autoreply add <词> <回> 添加规则"),
        Line::from("  /autoreply del <id>     删除规则"),
        Line::from("  /dnd [on|off|HH:MM-HH:MM] 免打扰设置"),
        Line::from("  /account list           查看账号列表"),
        Line::from("  /account add [name]     添加新账号"),
        Line::from("  /account switch <id>    切换账号"),
        Line::from("  Ctrl+1~5               快速切换账号"),
        Line::from("  /logout                 登出"),
        Line::from("  /help                   显示帮助"),
        Line::from(""),
        Line::from(Span::styled(
            "按任意键关闭",
            Style::default().fg(theme.dim),
        )),
    ];

    let block = Block::default()
        .title(" 帮助 ")
        .title_alignment(Alignment::Center)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.title))
        .style(Style::default().bg(theme.bg).fg(theme.fg));

    let paragraph = Paragraph::new(help_text).block(block);

    let popup = centered_rect(55, 85, area);
    frame.render_widget(Clear, popup);
    frame.render_widget(paragraph, popup);
}

fn render_qrcode_overlay(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let Some(ref qr_text) = app.qrcode_text else {
        return;
    };
    let qr_lines: Vec<&str> = qr_text.lines().collect();
    let qr_w = qr_lines.first().map(|l| l.chars().count()).unwrap_or(0) as u16 + 4;
    let qr_h = qr_lines.len() as u16 + 5;

    let pop_w = qr_w.min(area.width.saturating_sub(4));
    let pop_h = qr_h.min(area.height.saturating_sub(2));
    let pop_x = area.x + (area.width.saturating_sub(pop_w)) / 2;
    let pop_y = area.y + (area.height.saturating_sub(pop_h)) / 2;
    let pop_area = Rect::new(pop_x, pop_y, pop_w, pop_h);

    frame.render_widget(Clear, pop_area);

    let block = Block::default()
        .title(" 扫描二维码登录 ")
        .title_alignment(Alignment::Center)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.title))
        .style(Style::default().bg(Color::White).fg(Color::Black));

    let inner = block.inner(pop_area);
    frame.render_widget(block, pop_area);

    let mut content_lines: Vec<Line> = qr_lines
        .iter()
        .map(|l| {
            Line::from(Span::styled(
                format!(" {} ", l),
                Style::default().fg(Color::Black).bg(Color::White),
            ))
        })
        .collect();

    content_lines.push(Line::from(""));
    content_lines.push(Line::from(Span::styled(
        "请使用微信扫码登录",
        Style::default()
            .fg(Color::DarkGray)
            .bg(Color::White)
            .add_modifier(Modifier::BOLD),
    )));

    frame.render_widget(
        Paragraph::new(content_lines)
            .alignment(Alignment::Center)
            .style(Style::default().bg(Color::White)),
        inner,
    );
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let v = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(v[1])[1]
}

fn truncate_str(s: &str, max_width: usize) -> String {
    let limit = max_width.saturating_sub(2);
    let mut width = 0;
    let mut result = String::new();
    for c in s.chars() {
        let cw = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
        if width + cw > limit {
            result.push_str("..");
            return result;
        }
        width += cw;
        result.push(c);
    }
    result
}
