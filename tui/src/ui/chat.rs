use crate::app::{format_date_label, format_time, App, FocusPane, InputMode, MentionState, Message, MessageAction, SendStatus, ViewMode};
use crate::theme::Theme;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph};
use ratatui::Frame;
use unicode_width::UnicodeWidthStr;

pub fn render(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    if app.current_conversation_id.is_none() {
        render_empty(frame, area, theme);
        return;
    }

    let focused = app.view_mode == ViewMode::Chat
        && app.focus_pane == FocusPane::MessageList;
    let border_color = if focused { theme.title } else { theme.border };

    // 引用 banner 高度 + 多行输入高度
    let reply_height: u16 = if app.reply_to.is_some() { 2 } else { 0 };
    let input_line_count = app.input_line_count().max(1) as u16;
    let input_height = (input_line_count + 2).min(6); // 最多显示 4 行 + 边框

    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(0),
            Constraint::Length(reply_height),
            Constraint::Length(input_height),
        ])
        .split(area);

    render_messages(frame, layout[0], app, theme, border_color);

    if app.reply_to.is_some() {
        render_reply_banner(frame, layout[1], app, theme);
    }

    render_input(frame, layout[2], app, theme, border_color);

    if matches!(app.message_action, MessageAction::Menu(_)) {
        render_action_menu(frame, area, app, theme);
    }

    if app.mention_state != MentionState::Inactive {
        render_mention_picker(frame, area, app, theme);
    }

    if app.show_group_members {
        render_group_members_popup(frame, area, app, theme);
    }
}

fn render_group_members_popup(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let pop_w = area.width.min(50);
    let pop_h = area.height.saturating_sub(6).min(30);
    let pop_x = area.x + (area.width.saturating_sub(pop_w)) / 2;
    let pop_y = area.y + (area.height.saturating_sub(pop_h)) / 2;
    let pop_area = ratatui::layout::Rect::new(pop_x, pop_y, pop_w, pop_h);

    frame.render_widget(Clear, pop_area);

    let title = format!(" 群成员 ({}) ", app.group_member_list.len());
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.title))
        .style(Style::default().bg(theme.bg).fg(theme.fg));

    let inner = block.inner(pop_area);
    frame.render_widget(block, pop_area);

    let visible_h = inner.height.saturating_sub(1) as usize;
    let start = app.group_member_scroll;
    let end = (start + visible_h).min(app.group_member_list.len());

    let mut list_items: Vec<ListItem> = Vec::new();
    if start < end {
        for (i, m) in app.group_member_list[start..end].iter().enumerate() {
            let display = if !m.remark_name.is_empty() {
                format!("  {}（{}）", m.remark_name, m.nickname)
            } else {
                format!("  {}", m.nickname)
            };
            let style = if i == 0 && start > 0 {
                Style::default().fg(theme.dim)
            } else {
                Style::default().fg(theme.fg)
            };
            list_items.push(ListItem::new(Line::from(Span::styled(display, style))));
        }
    }

    let list = List::new(list_items);
    frame.render_widget(list, inner);

    if inner.height > 1 {
        let hint_area = ratatui::layout::Rect::new(inner.x, inner.y + inner.height - 1, inner.width, 1);
        frame.render_widget(
            Paragraph::new(Span::styled(
                " j/k 滚动  G/Esc 关闭",
                Style::default().fg(Color::DarkGray),
            )),
            hint_area,
        );
    }
}

fn render_empty(frame: &mut Frame, area: Rect, theme: &Theme) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.bg));

    let text = Paragraph::new("← 选择一个会话开始聊天\nTab 切换焦点  / 搜索")
        .block(block)
        .style(Style::default().fg(theme.dim))
        .alignment(Alignment::Center);

    frame.render_widget(text, area);
}

fn render_messages(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    theme: &Theme,
    border_color: Color,
) {
    let block = Block::default()
        .title(format!(" {} ", app.current_conversation_name))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(border_color))
        .style(Style::default().bg(theme.bg).fg(theme.fg));

    let inner_width = area.width.saturating_sub(2);
    let inner_height = area.height.saturating_sub(2) as usize;

    if app.messages.is_empty() {
        let empty = Paragraph::new("暂无消息")
            .block(block)
            .style(Style::default().fg(theme.dim))
            .alignment(Alignment::Center);
        frame.render_widget(empty, area);
        return;
    }

    // 虚拟滚动：大会话时只为可见区域附近的消息构建渲染行
    let msg_count = app.messages.len();
    let avg_lines_per_msg = 3usize;
    let viewport_msgs = (inner_height / avg_lines_per_msg).max(10);
    let buffer_factor = 2;

    let (slice_start, slice_end, use_virtual) = if msg_count > viewport_msgs * buffer_factor {
        let anchor = if app.message_scroll > 0 {
            msg_count.saturating_sub(app.message_scroll / avg_lines_per_msg)
        } else {
            msg_count
        };
        let s = anchor.saturating_sub(viewport_msgs * buffer_factor);
        let e = (anchor + viewport_msgs).min(msg_count);
        (s, e, true)
    } else {
        (0, msg_count, false)
    };

    let selected_offset = if use_virtual {
        app.selected_message.map(|idx| {
            if idx >= slice_start { Some(idx - slice_start) } else { None }
        }).flatten()
    } else {
        app.selected_message
    };

    let mut all_lines = build_message_lines(
        &app.messages[slice_start..slice_end],
        selected_offset,
        theme,
        inner_width,
        &app.highlight_query,
    );

    if app.has_more_messages || app.loading_more {
        let hint = if app.loading_more {
            Line::from(Span::styled(
                " ⏳ 加载中...",
                Style::default().fg(theme.dim),
            ))
        } else {
            Line::from(Span::styled(
                " ↑ k/PageUp 加载更多历史消息",
                Style::default().fg(theme.dim),
            ))
        };
        all_lines.insert(0, hint);
    }
    let total = all_lines.len();

    let scroll = if use_virtual { 0 } else { app.message_scroll.min(total.saturating_sub(inner_height)) };
    let end = total.saturating_sub(scroll);
    let start = end.saturating_sub(inner_height);

    let visible: Vec<Line> =
        all_lines.into_iter().skip(start).take(end - start).collect();

    let paragraph = Paragraph::new(Text::from(visible)).block(block);
    frame.render_widget(paragraph, area);
}

fn render_reply_banner(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    if let Some(ref msg) = app.reply_to {
        let preview = if msg.is_revoked {
            "[已撤回]".to_string()
        } else {
            let s = msg.content.lines().next().unwrap_or("").to_string();
            if s.chars().count() > 30 {
                format!("{}...", s.chars().take(30).collect::<String>())
            } else {
                s
            }
        };
        let name = if msg.is_from_self {
            "我".to_string()
        } else {
            msg.sender_name.clone()
        };

        let line = Line::from(vec![
            Span::styled(
                " 引用 ",
                Style::default()
                    .fg(theme.title)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("{}: {}  Esc 取消", name, preview),
                Style::default().fg(theme.dim),
            ),
        ]);
        frame.render_widget(
            Paragraph::new(line).style(Style::default().bg(theme.selected_bg)),
            area,
        );
    }
}

fn render_input(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    theme: &Theme,
    border_color: Color,
) {
    let is_editing = app.view_mode == ViewMode::Chat && app.input_mode == InputMode::Editing;

    let active_border = if is_editing { theme.title } else { border_color };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(active_border))
        .style(Style::default().bg(theme.input_bg));

    if !is_editing && app.input_is_empty() {
        let placeholder = Span::styled(
            "i 输入  / 命令  Tab 切换面板",
            Style::default().fg(theme.dim),
        );
        frame.render_widget(
            Paragraph::new(Line::from(placeholder)).block(block),
            area,
        );
        return;
    }

    // 多行输入渲染
    let lines: Vec<Line> = app
        .input_lines
        .iter()
        .map(|l| Line::from(Span::styled(l.clone(), Style::default().fg(theme.input_fg))))
        .collect();

    frame.render_widget(Paragraph::new(Text::from(lines)).block(block), area);

    if is_editing {
        let x = area.x + 1 + app.visual_cursor_position() as u16;
        let y = area.y + 1 + app.input_row as u16;
        frame.set_cursor_position((x, y));
    }
}

fn render_action_menu(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let items = app.menu_items();
    let selected = app.menu_selection().unwrap_or(0);

    let menu_width = 16u16;
    let menu_height = items.len() as u16 + 2;

    let x = area.x + area.width.saturating_sub(menu_width + 2);
    let y = area.y + area.height.saturating_sub(menu_height + 5);
    let popup = Rect { x, y, width: menu_width, height: menu_height };

    let list_items: Vec<ListItem> = items
        .iter()
        .map(|s| ListItem::new(Line::from(Span::raw(s.to_string()))))
        .collect();

    let list = List::new(list_items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(theme.title))
                .style(Style::default().bg(theme.bg)),
        )
        .highlight_style(
            Style::default()
                .bg(theme.selected_bg)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸ ");

    let mut state = ListState::default();
    state.select(Some(selected));

    frame.render_widget(Clear, popup);
    frame.render_stateful_widget(list, popup, &mut state);
}

fn render_mention_picker(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    if app.mention_filtered.is_empty() && !app.group_members.is_empty() {
        return; // 过滤无结果时不显示
    }
    let count = app.mention_filtered.len().max(1);
    let popup_h = (count as u16 + 2).min(8);
    let popup_w = 24u16;

    // 弹窗贴近输入框上方
    let x = area.x + 2;
    let y = area.y + area.height.saturating_sub(popup_h + 3);
    let popup = Rect {
        x,
        y,
        width: popup_w.min(area.width.saturating_sub(4)),
        height: popup_h,
    };

    let filter = app.mention_filter();
    let title = if filter.is_empty() {
        " @ 成员 ".to_string()
    } else {
        format!(" @ {} ", filter)
    };

    let items: Vec<ListItem> = app
        .mention_filtered
        .iter()
        .filter_map(|&i| app.group_members.get(i))
        .map(|(_, name)| ListItem::new(Line::from(Span::raw(format!("  {}", name)))))
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .title(title)
                .borders(Borders::ALL)
                .border_style(Style::default().fg(theme.title))
                .style(Style::default().bg(theme.bg)),
        )
        .highlight_style(
            Style::default()
                .bg(theme.selected_bg)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸ ");

    let mut state = ListState::default();
    state.select(Some(app.mention_selected));

    frame.render_widget(Clear, popup);
    frame.render_stateful_widget(list, popup, &mut state);
}

/// 将文本按高亮词分割为 Span 列表
fn highlight_spans(text: &str, query: &str, normal: Style, highlight: Style) -> Vec<Span<'static>> {
    if query.is_empty() {
        return vec![Span::styled(text.to_string(), normal)];
    }
    let lower_text = text.to_lowercase();
    let lower_query = query.to_lowercase();
    let mut spans = Vec::new();
    let mut pos = 0;
    let bytes = text.as_bytes();
    let qlen = lower_query.len();
    while pos <= text.len().saturating_sub(qlen) {
        if lower_text[pos..].starts_with(&lower_query) {
            let matched = &text[pos..pos + qlen];
            spans.push(Span::styled(matched.to_string(), highlight));
            pos += qlen;
        } else {
            // 找下一个字符边界
            let ch_len = bytes[pos..].iter().position(|&b| b < 128 || b >= 0xC0)
                .map(|i| if i == 0 {
                    // multi-byte: find length
                    let b = bytes[pos];
                    if b >= 0xF0 { 4 } else if b >= 0xE0 { 3 } else if b >= 0xC0 { 2 } else { 1 }
                } else { i })
                .unwrap_or(1);
            let ch = &text[pos..pos + ch_len];
            if let Some(last) = spans.last_mut() {
                if last.style == normal {
                    let s = last.content.to_mut();
                    s.push_str(ch);
                    pos += ch_len;
                    continue;
                }
            }
            spans.push(Span::styled(ch.to_string(), normal));
            pos += ch_len;
        }
    }
    if pos < text.len() {
        let tail = text[pos..].to_string();
        if let Some(last) = spans.last_mut() {
            if last.style == normal {
                last.content.to_mut().push_str(&tail);
            } else {
                spans.push(Span::styled(tail, normal));
            }
        } else {
            spans.push(Span::styled(tail, normal));
        }
    }
    if spans.is_empty() {
        spans.push(Span::styled(text.to_string(), normal));
    }
    spans
}

fn build_message_lines<'a>(
    messages: &[Message],
    selected_message: Option<usize>,
    theme: &Theme,
    width: u16,
    highlight_query: &str,
) -> Vec<Line<'a>> {
    let mut lines = Vec::new();
    let w = width as usize;
    let mut last_date = String::new();

    for (idx, msg) in messages.iter().enumerate() {
        let is_selected = selected_message == Some(idx);

        // 日期分割线
        let date_label = format_date_label(&msg.created_at);
        if !date_label.is_empty() && date_label != last_date {
            last_date = date_label.clone();
            let sep_text = format!("── {} ──", date_label);
            let pad_total = w.saturating_sub(sep_text.len());
            let pad_left = pad_total / 2;
            let pad_right = pad_total - pad_left;
            let full = format!("{}{}{}", " ".repeat(pad_left), sep_text, " ".repeat(pad_right));
            lines.push(Line::from(Span::styled(
                full,
                Style::default().fg(Color::DarkGray).add_modifier(Modifier::ITALIC),
            )));
        }

        // 系统消息/拍一拍：居中单行展示
        if matches!(msg.msg_type.as_str(), "system" | "tickle") {
            let text = format!("─ {} ─", msg.content);
            let style = Style::default().fg(theme.dim).add_modifier(Modifier::ITALIC);
            let sel_style = if is_selected {
                style.bg(theme.selected_bg)
            } else {
                style
            };
            lines.push(Line::from(Span::styled(text, sel_style)));
            lines.push(Line::from(""));
            continue;
        }

        let name = if msg.is_from_self {
            "我".to_string()
        } else {
            msg.sender_name.clone()
        };
        let time = format_time(&msg.created_at);

        // 发送状态图标
        let status_icon = if msg.is_from_self {
            match &msg.send_status {
                Some(SendStatus::Sending) => " ⏳",
                Some(SendStatus::Failed) => " ✗",
                _ => " ✓",
            }
        } else {
            ""
        };

        let name_w = UnicodeWidthStr::width(name.as_str());
        let time_w = time.len() + status_icon.len();
        let pad = w.saturating_sub(name_w + time_w + 2);

        let name_color = if msg.is_from_self {
            theme.title
        } else {
            Color::Rgb(166, 227, 161)
        };
        let status_color = match &msg.send_status {
            Some(SendStatus::Sending) => theme.dim,
            Some(SendStatus::Failed) => theme.status_offline,
            _ => theme.dim,
        };

        let header_bg = if is_selected { theme.selected_bg } else { theme.bg };
        let content_bg = header_bg;

        lines.push(Line::from(vec![
            Span::styled(
                if is_selected { "▶ " } else { "  " },
                Style::default().fg(theme.title),
            ),
            Span::styled(
                name,
                Style::default()
                    .fg(name_color)
                    .bg(header_bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(" ".repeat(pad.saturating_sub(2)), Style::default().bg(header_bg)),
            Span::styled(time, Style::default().fg(theme.timestamp).bg(header_bg)),
            Span::styled(status_icon.to_string(), Style::default().fg(status_color).bg(header_bg)),
        ]));

        if msg.is_revoked {
            lines.push(Line::from(Span::styled(
                "  [消息已撤回]".to_string(),
                Style::default()
                    .fg(theme.dim)
                    .bg(content_bg)
                    .add_modifier(Modifier::ITALIC),
            )));
            // 防撤回：显示原始内容
            if !msg.original_content.is_empty() {
                lines.push(Line::from(vec![
                    Span::styled(
                        "  [防撤回] ",
                        Style::default()
                            .fg(Color::Rgb(250, 179, 135))
                            .bg(content_bg)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        msg.original_content.clone(),
                        Style::default()
                            .fg(theme.dim)
                            .bg(content_bg)
                            .add_modifier(Modifier::ITALIC),
                    ),
                ]));
            }
        } else if msg.content.is_empty() {
            let type_hint = match msg.msg_type.as_str() {
                "image" => "  [图片]",
                "video" => "  [视频]",
                "voice" => "  [语音]",
                "file" => "  [文件]",
                "sticker" => "  [表情]",
                _ => "  [消息]",
            };
            lines.push(Line::from(Span::styled(
                type_hint.to_string(),
                Style::default().fg(theme.dim).bg(content_bg),
            )));
        } else {
            let content_style = Style::default().fg(theme.fg).bg(content_bg);
            let highlight_style = Style::default()
                .fg(Color::Rgb(30, 30, 46))
                .bg(Color::Rgb(249, 226, 175))
                .add_modifier(Modifier::BOLD);
            for text_line in msg.content.lines() {
                let mut spans = vec![Span::styled("  ".to_string(), content_style)];
                spans.extend(highlight_spans(text_line, highlight_query, content_style, highlight_style));
                lines.push(Line::from(spans));
            }
        }

        lines.push(Line::from(""));
    }

    lines
}
