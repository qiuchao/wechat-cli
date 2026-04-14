use crate::app::{format_date_label, format_time, App, FocusPane, InputMode, MentionState, Message, MessageAction, MSG_SCROLL_BOTTOM, SendStatus, ViewMode};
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

    let msg_focused = app.view_mode == ViewMode::Chat
        && app.focus_pane == FocusPane::MessageList;
    let input_focused = app.view_mode == ViewMode::Chat
        && app.focus_pane == FocusPane::InputBox;
    let msg_border_color = if msg_focused { theme.title } else { theme.border };
    let input_border_color = if input_focused { theme.title } else { theme.border };

    // 引用 banner 高度 + 多行输入高度（自动伸缩，最多 input_max_lines 行）
    let reply_height: u16 = if app.reply_to.is_some() { 2 } else { 0 };
    // 计算包含长行折行后的视觉行数
    let inner_w = area.width.saturating_sub(2) as usize; // border 左右各 1
    let content_lines: usize = if inner_w == 0 {
        app.input_line_count().max(1)
    } else {
        app.input_lines.iter()
            .map(|line| wrap_line(line, inner_w).len())
            .sum::<usize>()
            .max(1)
    };
    let visible_lines = content_lines.min(app.input_max_lines) as u16;
    let input_height = visible_lines + 2; // +2 for border

    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(0),
            Constraint::Length(reply_height),
            Constraint::Length(input_height),
        ])
        .split(area);

    render_messages(frame, layout[0], app, theme, msg_border_color);

    if app.reply_to.is_some() {
        render_reply_banner(frame, layout[1], app, theme);
    }

    render_input(frame, layout[2], app, theme, input_border_color);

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

    let text = Paragraph::new("← 选择一个会话开始聊天\nTab 切换焦点  Ctrl+F 搜索")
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

    // 把精确视口高度写回 app，供滚动逻辑使用（Cell 允许 &App 下写）
    app.msg_viewport_height.set(inner_height);

    if app.messages.is_empty() {
        let empty = Paragraph::new("暂无消息")
            .block(block)
            .style(Style::default().fg(theme.dim))
            .alignment(Alignment::Center);
        frame.render_widget(empty, area);
        return;
    }

    // 构建全部消息行（无虚拟裁剪，滚动靠行偏移实现）
    let multi_selected_all: std::collections::HashSet<usize> = app.multi_selected.iter().copied().collect();

    let msg_focused = app.view_mode == ViewMode::Chat && app.focus_pane == FocusPane::MessageList;
    let effective_selected = if msg_focused { app.selected_message } else { None };
    let (mut all_lines, mut start_lines) = build_message_lines(
        &app.messages,
        effective_selected,
        app.unread_marker_index,
        &multi_selected_all,
        app.multi_select_mode,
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
                " ↑ PageUp 加载更多历史消息",
                Style::default().fg(theme.dim),
            ))
        };
        // 顶部插入一行提示，所有消息起始行号 +1
        all_lines.insert(0, hint);
        for s in &mut start_lines {
            *s += 1;
        }
    }

    let total = all_lines.len();
    // 把实际总行数和每条消息起始行号写回 app，供滚动逻辑使用
    app.msg_total_lines.set(total);
    app.msg_start_lines.set(start_lines);

    let scroll = if total <= inner_height {
        0
    } else {
        let bottom_aligned = total - inner_height;
        if app.message_scroll >= MSG_SCROLL_BOTTOM {
            // 哨兵：底部对齐（默认状态）
            bottom_aligned
        } else {
            app.message_scroll.min(bottom_aligned)
        }
    };

    let visible: Vec<Line> = all_lines.into_iter().skip(scroll).take(inner_height).collect();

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
        let name = msg.sender_name.clone();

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
    let input_focused = app.view_mode == ViewMode::Chat
        && (app.focus_pane == FocusPane::InputBox || is_editing);

    let active_border = if is_editing { theme.title } else { border_color };
    let effective_input_bg = if input_focused { theme.input_bg } else { theme.bg };

    let inner_w = area.width.saturating_sub(2) as usize;

    // 标题显示当前行/总行数（多行时）
    let total_lines = app.input_lines.len();
    let block = if total_lines > 1 {
        let over_max = total_lines > app.input_max_lines;
        let scroll_hint = if app.input_scroll > 0 {
            format!(" ↑{} ", app.input_scroll)
        } else {
            String::new()
        };
        let title = if over_max {
            format!(
                "{}第 {}/{} 行  超过 {} 行自动滚动",
                scroll_hint,
                app.input_row + 1,
                total_lines,
                app.input_max_lines,
            )
        } else {
            format!("第 {}/{} 行  Shift+Enter 换行", app.input_row + 1, total_lines)
        };
        Block::default()
            .title(Span::styled(title, Style::default().fg(theme.dim)))
            .borders(Borders::ALL)
            .border_style(Style::default().fg(active_border))
            .style(Style::default().bg(effective_input_bg))
    } else {
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(active_border))
            .style(Style::default().bg(effective_input_bg))
    };

    if !is_editing && app.input_is_empty() {
        let placeholder = Span::styled(
            "i/Enter 输入  Shift+Enter 换行  / 命令  Tab 切换面板",
            Style::default().fg(theme.dim),
        );
        frame.render_widget(
            Paragraph::new(Line::from(placeholder)).block(block),
            area,
        );
        return;
    }

    let inner_h = area.height.saturating_sub(2) as usize;
    let scroll = app.input_scroll;

    let has_top_hint = scroll > 0;
    let content_h = if has_top_hint { inner_h.saturating_sub(1) } else { inner_h };

    app.input_viewport_h.set(content_h.max(1));

    let end = (scroll + content_h).min(app.input_lines.len());

    // 将逻辑行折行为视觉行，同时计算光标位置
    let style = Style::default().fg(theme.input_fg).bg(effective_input_bg);
    let mut visual_lines: Vec<Line> = Vec::new();
    let mut cursor_visual_y: usize = 0;
    let mut cursor_visual_x: usize = 0;
    let mut found_cursor = false;

    if has_top_hint {
        visual_lines.push(Line::from(Span::styled(
            format!("  ┄┄ 上方还有 {} 行 ┄┄", scroll),
            Style::default().fg(theme.dim),
        )));
    }

    for logical_row in scroll..end {
        let raw_line = &app.input_lines[logical_row];
        let wrapped = if inner_w > 0 { wrap_line(raw_line, inner_w) } else { vec![raw_line.clone()] };

        // 计算光标在此逻辑行的视觉位置
        if is_editing && logical_row == app.input_row && !found_cursor {
            let before_cursor: String = raw_line.chars().take(app.cursor_position).collect();
            let before_w = UnicodeWidthStr::width(before_cursor.as_str());
            let mut accum_w = 0usize;
            for (wi, seg) in wrapped.iter().enumerate() {
                let seg_w = UnicodeWidthStr::width(seg.as_str());
                if accum_w + seg_w >= before_w {
                    cursor_visual_y = visual_lines.len() + wi;
                    cursor_visual_x = before_w - accum_w;
                    found_cursor = true;
                    break;
                }
                accum_w += seg_w;
            }
            if !found_cursor {
                cursor_visual_y = visual_lines.len() + wrapped.len().saturating_sub(1);
                cursor_visual_x = before_w.saturating_sub(accum_w);
                found_cursor = true;
            }
        }

        for seg in &wrapped {
            visual_lines.push(Line::from(Span::styled(seg.clone(), style)));
        }

        if visual_lines.len() >= content_h + (if has_top_hint { 1 } else { 0 }) {
            break;
        }
    }

    // 截断到可见高度
    let max_vis = inner_h;
    if visual_lines.len() > max_vis {
        visual_lines.truncate(max_vis);
    }

    frame.render_widget(Paragraph::new(Text::from(visual_lines)).block(block), area);

    if is_editing {
        let x = area.x + 1 + cursor_visual_x as u16;
        let y = area.y + 1 + cursor_visual_y as u16;
        if y < area.y + area.height.saturating_sub(1) && x < area.x + area.width.saturating_sub(1) {
            frame.set_cursor_position((x, y));
        }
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
    // 没有匹配结果时不显示（但如果群成员还没加载 filtered 也是空，显示"加载中"提示）
    if app.mention_filtered.is_empty() {
        if app.group_members.is_empty() {
            // 成员尚未加载，显示提示
            let popup_h = 3u16;
            let popup_w = 20u16;
            let x = area.x + 2;
            let y = area.y + area.height.saturating_sub(popup_h + 3);
            let popup = Rect { x, y, width: popup_w, height: popup_h };
            frame.render_widget(Clear, popup);
            frame.render_widget(
                Paragraph::new(Span::styled(" ⏳ 加载成员中…", Style::default().fg(theme.dim)))
                    .block(Block::default().borders(Borders::ALL)
                        .border_style(Style::default().fg(theme.border))
                        .style(Style::default().bg(theme.bg))),
                popup,
            );
        }
        // 有成员但过滤无结果：不显示弹窗
        return;
    }

    let count = app.mention_filtered.len();
    // 最多显示 8 条，弹窗宽度自适应成员名字长度
    let max_show = count.min(8);
    let max_name_len = app.mention_filtered.iter()
        .filter_map(|&i| app.group_members.get(i))
        .map(|(_, name)| name.chars().count())
        .max()
        .unwrap_or(8);
    let popup_w = (max_name_len as u16 + 6).max(20).min(area.width.saturating_sub(4));
    let popup_h = max_show as u16 + 2;

    // 贴近输入框左上方
    let x = area.x + 2;
    let y = area.y + area.height.saturating_sub(popup_h + 3);
    let popup = Rect { x, y, width: popup_w, height: popup_h };

    let filter = app.mention_filter();
    let title = if filter.is_empty() {
        format!(" @ 群成员 ({}) ", count)
    } else {
        format!(" @ {} ({}) ", filter, count)
    };

    let items: Vec<ListItem> = app
        .mention_filtered
        .iter()
        .take(max_show)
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
        .highlight_style(Style::default().bg(theme.selected_bg).add_modifier(Modifier::BOLD))
        .highlight_symbol("▸ ");

    let mut state = ListState::default();
    state.select(Some(app.mention_selected));

    frame.render_widget(Clear, popup);
    frame.render_stateful_widget(list, popup, &mut state);

    // 若有更多未显示的结果，在弹窗底部边框外显示提示
    if count > max_show {
        let hint_y = y + popup_h;
        if hint_y < area.y + area.height {
            let hint_area = Rect { x, y: hint_y, width: popup_w, height: 1 };
            frame.render_widget(
                Paragraph::new(Span::styled(
                    format!(" … 还有 {} 人，继续输入筛选", count - max_show),
                    Style::default().fg(theme.dim).add_modifier(Modifier::ITALIC),
                )),
                hint_area,
            );
        }
    }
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
    unread_marker: Option<usize>,
    multi_selected: &std::collections::HashSet<usize>,
    multi_select_mode: bool,
    theme: &Theme,
    width: u16,
    highlight_query: &str,
) -> (Vec<Line<'a>>, Vec<usize>) {
    // 同天内每隔此条数插入一次时间提示
    const SAME_DAY_INTERVAL: usize = 50;

    let mut lines = Vec::new();
    // 每条消息在 lines 里的起始行号（在插入该消息的第一行前记录）
    let mut start_lines: Vec<usize> = Vec::with_capacity(messages.len());
    let w = width as usize;
    let mut last_date = String::new();
    // 当天已显示过的消息计数（自上次日期/时间分割线后）
    let mut same_day_count: usize = 0;

    for (idx, msg) in messages.iter().enumerate() {
        let is_selected = selected_message == Some(idx);
        let is_multi_checked = multi_selected.contains(&idx);

        // 未读分割线（在该消息之前插入）
        if unread_marker == Some(idx) {
            let label = "─── 以下为未读消息 ───";
            let pad_total = w.saturating_sub(label.len());
            let pad_left = pad_total / 2;
            let pad_right = pad_total - pad_left;
            let full = format!("{}{}{}", " ".repeat(pad_left), label, " ".repeat(pad_right));
            lines.push(Line::from(Span::styled(
                full,
                Style::default()
                    .fg(Color::Rgb(243, 139, 168))
                    .add_modifier(Modifier::BOLD),
            )));
        }

        let date_label = format_date_label(&msg.created_at);
        let date_changed = !date_label.is_empty() && date_label != last_date;

        if date_changed {
            // 跨天：只显示日期（今天 / 昨天 / M月D日 / YYYY-MM-DD），不附加时间
            last_date = date_label.clone();
            same_day_count = 0;
            push_time_separator(&mut lines, &date_label, w, false);
        } else if same_day_count > 0 && same_day_count % SAME_DAY_INTERVAL == 0 {
            // 同天内每 SAME_DAY_INTERVAL 条插入一次日期提示（与跨天规则相同）
            if !last_date.is_empty() {
                push_time_separator(&mut lines, &last_date, w, true);
            }
        }

        same_day_count += 1;

        // 记录该消息在 lines 中的起始行号
        start_lines.push(lines.len());


        // 系统消息/拍一拍/群改名/语音通话：居中展示，支持换行
        if matches!(msg.msg_type.as_str(), "system" | "tickle" | "group_rename" | "voip") {
            let clean = strip_html_tags(&msg.content);
            let style = Style::default().fg(theme.dim).add_modifier(Modifier::ITALIC);
            let sel_style = if is_selected { style.bg(theme.selected_bg) } else { style };
            // 每段文本按宽度折行后居中显示
            for raw_line in clean.lines() {
                let raw_line = raw_line.trim();
                if raw_line.is_empty() { continue; }
                for wrapped in wrap_line(raw_line, w.saturating_sub(4).max(1)) {
                    let content_w = UnicodeWidthStr::width(wrapped.as_str());
                    let pad = w.saturating_sub(content_w + 2);
                    let left = pad / 2;
                    let right = pad - left;
                    let text = format!("{} {} {}", "─".repeat(left.max(1)), wrapped, "─".repeat(right.max(1)));
                    lines.push(Line::from(Span::styled(text, sel_style)));
                }
            }
            lines.push(Line::from(""));
            continue;
        }

        let name = if msg.is_from_self {
            "我".to_string()
        } else {
            msg.sender_name.clone()
        };
        let time = format_time(&msg.created_at);

        // 发送状态图标（仅发送中/失败时显示）
        let status_icon = if msg.is_from_self {
            match &msg.send_status {
                Some(SendStatus::Sending) => " ⏳",
                Some(SendStatus::Failed) => " ✗",
                _ => "",
            }
        } else {
            ""
        };

        let name_w = UnicodeWidthStr::width(name.as_str());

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

        let header_bg = if is_multi_checked {
            Color::Rgb(45, 55, 72) // 多选已勾选：深蓝灰
        } else if is_selected {
            theme.selected_bg
        } else {
            theme.bg
        };
        let content_bg = header_bg;
        let bg_style = Style::default().bg(header_bg);

        // 把 spans 组成的行填满 w 列后 push，确保背景色覆盖整行
        let push_full = |lines: &mut Vec<Line<'a>>, mut spans: Vec<Span<'a>>, used_w: usize| {
            let fill = w.saturating_sub(used_w);
            if fill > 0 {
                spans.push(Span::styled(" ".repeat(fill), bg_style));
            }
            lines.push(Line::from(spans).style(bg_style));
        };

        // 指示符：多选模式下显示勾选框，否则显示选中箭头
        let indicator = if multi_select_mode {
            if is_multi_checked { "☑ " } else { "☐ " }
        } else if is_selected {
            "▶ "
        } else {
            "  "
        };
        let indicator_color = if is_multi_checked {
            Color::Rgb(137, 220, 235)
        } else {
            theme.title
        };

        // @标记
        let at_badge = if msg.is_at_me() { " [@]" } else { "" };
        let at_badge_w = UnicodeWidthStr::width(at_badge);

        // 标题行：指示符(2) + 名字 + @标记 + 填充 + 时间 + 状态
        let actual_time_w = UnicodeWidthStr::width(time.as_str()) + status_icon.len();
        let actual_pad = w.saturating_sub(2 + name_w + at_badge_w + actual_time_w);
        let header_used = 2 + name_w + at_badge_w + actual_pad + actual_time_w;
        let mut header_spans = vec![
            Span::styled(indicator, Style::default().fg(indicator_color).bg(header_bg)),
            Span::styled(name, Style::default().fg(name_color).bg(header_bg).add_modifier(Modifier::BOLD)),
        ];
        if !at_badge.is_empty() {
            header_spans.push(Span::styled(
                at_badge.to_string(),
                Style::default().fg(Color::Rgb(250, 179, 135)).bg(header_bg).add_modifier(Modifier::BOLD),
            ));
        }
        header_spans.push(Span::styled(" ".repeat(actual_pad), bg_style));
        header_spans.push(Span::styled(time, Style::default().fg(theme.timestamp).bg(header_bg)));
        header_spans.push(Span::styled(status_icon.to_string(), Style::default().fg(status_color).bg(header_bg)));
        push_full(&mut lines, header_spans, header_used);

        // 引用块
        if msg.reply_to_id > 0 {
            let quote_sender = if msg.reply_to_sender.is_empty() {
                "引用消息".to_string()
            } else {
                msg.reply_to_sender.clone()
            };
            let quote_content = if msg.reply_to_content.is_empty() {
                "[已撤回或无法加载]".to_string()
            } else {
                let s: String = msg.reply_to_content.lines().next().unwrap_or("").chars().take(40).collect();
                if msg.reply_to_content.chars().count() > 40 { format!("{}…", s) } else { s }
            };
            let quote_bg = if is_selected || is_multi_checked { header_bg } else { Color::Rgb(49, 50, 68) };
            let prefix_str = "  ┃ ";
            let sender_str = format!("{}: ", quote_sender);
            let prefix_w = UnicodeWidthStr::width(prefix_str);
            let sender_w = UnicodeWidthStr::width(sender_str.as_str());
            let quote_w = UnicodeWidthStr::width(quote_content.as_str());
            push_full(&mut lines, vec![
                Span::styled(prefix_str, Style::default().fg(Color::Rgb(137, 180, 250)).bg(quote_bg)),
                Span::styled(sender_str, Style::default().fg(Color::Rgb(137, 180, 250)).bg(quote_bg).add_modifier(Modifier::BOLD)),
                Span::styled(quote_content, Style::default().fg(Color::Rgb(166, 173, 200)).bg(quote_bg).add_modifier(Modifier::ITALIC)),
            ], prefix_w + sender_w + quote_w);
        }

        if msg.is_revoked {
            let revoke_str = "  [消息已撤回]";
            let revoke_w = UnicodeWidthStr::width(revoke_str);
            push_full(&mut lines, vec![
                Span::styled(revoke_str.to_string(), Style::default().fg(theme.dim).bg(content_bg).add_modifier(Modifier::ITALIC)),
            ], revoke_w);
            if !msg.original_content.is_empty() {
                let orig = clean_message_content(&msg.original_content, &msg.msg_type);
                let label = "  [防撤回] ";
                let label_w = UnicodeWidthStr::width(label);
                let orig_w = UnicodeWidthStr::width(orig.as_str());
                push_full(&mut lines, vec![
                    Span::styled(label.to_string(), Style::default().fg(Color::Rgb(250, 179, 135)).bg(content_bg).add_modifier(Modifier::BOLD)),
                    Span::styled(orig, Style::default().fg(theme.dim).bg(content_bg).add_modifier(Modifier::ITALIC)),
                ], label_w + orig_w);
            }
        } else {
            // 对于媒体类消息，content 中可能含原始 XML，需要显示为友好标签
            let media_hint = media_type_hint(&msg.msg_type);
            if let Some(hint) = media_hint {
                // 媒体类：如果 content 包含文件名/标题等有用信息，附在括号后
                let display = build_media_display(hint, &msg.content, &msg.msg_type);
                let hint_w = UnicodeWidthStr::width(display.as_str());
                push_full(&mut lines, vec![
                    Span::styled(display, Style::default().fg(theme.dim).bg(content_bg)),
                ], hint_w);
            } else if msg.content.is_empty() {
                let type_hint = "  [消息]";
                let hint_w = UnicodeWidthStr::width(type_hint);
                push_full(&mut lines, vec![
                    Span::styled(type_hint.to_string(), Style::default().fg(theme.dim).bg(content_bg)),
                ], hint_w);
            } else {
                let content_style = Style::default().fg(theme.fg).bg(content_bg);
                let highlight_style = Style::default()
                    .fg(Color::Rgb(30, 30, 46))
                    .bg(Color::Rgb(249, 226, 175))
                    .add_modifier(Modifier::BOLD);
                // 2 列缩进，剩余宽度用于正文
                let text_w = w.saturating_sub(2).max(1);
                for text_line in msg.content.lines() {
                    // 按显示宽度折行
                    for wrapped in wrap_line(text_line, text_w) {
                        let indent = Span::styled("  ", content_style);
                        let mut spans = vec![indent];
                        let hl_spans = highlight_spans(&wrapped, highlight_query, content_style, highlight_style);
                        let used = 2 + hl_spans.iter().map(|s| UnicodeWidthStr::width(s.content.as_ref())).sum::<usize>();
                        spans.extend(hl_spans);
                        push_full(&mut lines, spans, used);
                    }
                }
                // article 类型：在标题后追加显示摘要
                if msg.msg_type == "article" && !msg.extra_data.is_empty() {
                    if let Ok(extra) = serde_json::from_str::<serde_json::Value>(&msg.extra_data) {
                        let desc = extra.get("article_desc").and_then(|v| v.as_str()).unwrap_or("");
                        if !desc.is_empty() {
                            let desc_style = Style::default().fg(theme.dim).bg(content_bg);
                            let sep = "  ─────────────────";
                            let sep_w = UnicodeWidthStr::width(sep);
                            push_full(&mut lines, vec![
                                Span::styled(sep.to_string(), Style::default().fg(theme.border).bg(content_bg)),
                            ], sep_w);
                            for desc_line in desc.lines() {
                                for wrapped in wrap_line(desc_line, text_w) {
                                    let indent = Span::styled("  ", desc_style);
                                    let hl_spans = highlight_spans(&wrapped, highlight_query, desc_style, highlight_style);
                                    let used = 2 + hl_spans.iter().map(|s| UnicodeWidthStr::width(s.content.as_ref())).sum::<usize>();
                                    let mut spans = vec![indent];
                                    spans.extend(hl_spans);
                                    push_full(&mut lines, spans, used);
                                }
                            }
                        }
                    }
                }
            }
        }

        // 空行分隔（用背景色填满）
        push_full(&mut lines, vec![], 0);
    }

    (lines, start_lines)
}

/// 判断消息类型是否为媒体/特殊类型，返回对应友好标签前缀（含缩进）
/// 返回 None 表示是普通文本消息，应直接渲染 content
fn media_type_hint(msg_type: &str) -> Option<&'static str> {
    match msg_type {
        "image" => Some("  [图片]"),
        "video" => Some("  [视频]"),
        "voice" => Some("  [语音]"),
        "sticker" | "emoticon" => Some("  [表情]"),
        "location" => Some("  [位置]"),
        "card" => Some("  [名片]"),
        "redpacket" => Some("  [🧧红包]"),
        "transfer" => Some("  [💰转账]"),
        "tickle" => Some("  [拍一拍]"),
        "voip" => Some("  [📞通话]"),
        "group_rename" => Some("  [群改名]"),
        "friend_add" => Some("  [👤好友请求]"),
        "recalled" => Some("  [撤回了一条消息]"),
        "file" => Some("  [文件]"),
        _ => None,
    }
}

/// 构建媒体消息的显示文本
/// 对于 file/article 类型，content 已经是格式化好的中文（如 "[文件] xxx.zip"），
/// 对于其他媒体类型，content 通常是原始 XML，直接使用 hint。
fn build_media_display(hint: &str, content: &str, msg_type: &str) -> String {
    match msg_type {
        "location" if !content.is_empty() && !looks_like_xml(content) => {
            // 位置消息 content 可能有可读地址
            let first = content.lines().next().unwrap_or("").trim();
            if first.is_empty() {
                hint.to_string()
            } else {
                format!("  [位置] {}", first)
            }
        }
        "card" if !content.is_empty() && !looks_like_xml(content) => {
            content_or_hint(hint, content)
        }
        _ => hint.to_string(),
    }
}

/// 判断字符串是否像 XML（以 < 开头或含有 XML 声明）
fn looks_like_xml(s: &str) -> bool {
    let trimmed = s.trim_start();
    trimmed.starts_with('<') || trimmed.starts_with("<?xml")
}

fn content_or_hint(hint: &str, content: &str) -> String {
    if content.is_empty() || looks_like_xml(content) {
        hint.to_string()
    } else {
        content.to_string()
    }
}

/// 对防撤回内容进行清洗：如果是 XML 则返回类型提示，否则返回原内容
fn clean_message_content(content: &str, msg_type: &str) -> String {
    if looks_like_xml(content) {
        media_type_hint(msg_type)
            .map(|h| h.trim().to_string())
            .unwrap_or_else(|| "[消息]".to_string())
    } else {
        content.to_string()
    }
}

/// 插入时间/日期分割线，居中显示
/// `subtle = true` 时用更淡的样式（同天内时间戳），否则用稍亮的样式（跨天日期）
fn push_time_separator<'a>(lines: &mut Vec<Line<'a>>, label: &str, w: usize, subtle: bool) {
    // 样式：日期用白色，时间戳用更暗的灰
    let style = if subtle {
        Style::default().fg(Color::Rgb(88, 91, 112))
    } else {
        Style::default().fg(Color::Rgb(147, 153, 178)).add_modifier(Modifier::BOLD)
    };

    // 两侧用细线延伸，中间放标签，整体居中
    let inner = format!("  {}  ", label);
    let inner_w = inner.chars().count();
    let line_w = w.saturating_sub(inner_w) / 2;
    let line_char = if subtle { "┄" } else { "─" };
    let left_line: String = line_char.repeat(line_w);
    let right_line: String = line_char.repeat(w.saturating_sub(inner_w + line_w));
    let full = format!("{}{}{}", left_line, inner, right_line);

    lines.push(Line::from(Span::styled(full, style)));
}

/// 去除字符串中的 HTML/XML 标签（含微信自定义标签如 <_wc_custom_link_>），
/// 保留标签内的文本内容，清理多余空白。
fn strip_html_tags(s: &str) -> String {
    let mut result = String::new();
    let mut in_tag = false;
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '<' {
            in_tag = true;
        } else if ch == '>' {
            in_tag = false;
            // 标签结束后加个空格，避免前后文字粘连
            if result.ends_with(|c: char| !c.is_whitespace()) {
                result.push(' ');
            }
        } else if !in_tag {
            result.push(ch);
        }
    }
    // 合并连续空白，去首尾空格
    let collapsed: String = result.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed
}

/// 按显示宽度折行，正确处理中文等双宽字符。
/// 返回折行后的各段字符串（不含换行符）。
/// 若原行为空，返回含一个空字符串的 Vec（保留空行）。
fn wrap_line(line: &str, max_w: usize) -> Vec<String> {
    if max_w == 0 {
        return vec![line.to_string()];
    }
    let mut result = Vec::new();
    let mut cur = String::new();
    let mut cur_w = 0usize;

    for ch in line.chars() {
        let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(1);
        if cur_w + cw > max_w && !cur.is_empty() {
            result.push(cur.clone());
            cur.clear();
            cur_w = 0;
        }
        cur.push(ch);
        cur_w += cw;
    }
    if cur.is_empty() && result.is_empty() {
        // 原行本身为空
        result.push(String::new());
    } else if !cur.is_empty() {
        result.push(cur);
    }
    result
}
