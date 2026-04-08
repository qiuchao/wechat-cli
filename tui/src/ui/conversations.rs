use crate::app::{format_time, App, Conversation, FocusPane, ViewMode};
use crate::theme::Theme;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::Frame;
use unicode_width::UnicodeWidthStr;

pub fn render(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let focused = (app.view_mode == ViewMode::Chat || app.view_mode == ViewMode::Conversations)
        && app.focus_pane == FocusPane::ConversationList;
    let border_color = if focused { theme.title } else { theme.border };

    // ── Tab 标签行（在 block 外上方 1 行） ───────────────────────────────
    // 把区域分为：上方 1 行 tab bar + 剩余 block 区域
    let (tab_area, block_area) = if area.height > 3 {
        let chunks = ratatui::layout::Layout::default()
            .direction(ratatui::layout::Direction::Vertical)
            .constraints([
                ratatui::layout::Constraint::Length(1),
                ratatui::layout::Constraint::Min(0),
            ])
            .split(area);
        (Some(chunks[0]), chunks[1])
    } else {
        (None, area)
    };

    // 计算公众号未读总数
    let official_unread: i64 = app.conversations.iter()
        .filter(|c| c.conv_type == "official")
        .map(|c| c.unread_count)
        .sum();

    if let Some(tab_area) = tab_area {
        let tabs = [
            ("私聊", 0u8),
            ("公众号", 2u8),
        ];
        let mut spans: Vec<Span> = Vec::new();
        for (i, (label, filter)) in tabs.iter().enumerate() {
            if i > 0 {
                spans.push(Span::styled(" │ ", Style::default().fg(theme.border)));
            }
            let active = app.conv_filter == *filter || (app.conv_filter == 1 && *filter == 0);
            let text = if *filter == 2 && official_unread > 0 {
                format!("{} [{}]", label, official_unread)
            } else {
                label.to_string()
            };
            if active {
                spans.push(Span::styled(
                    format!(" {} ", text),
                    Style::default()
                        .fg(theme.title)
                        .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
                ));
            } else {
                spans.push(Span::styled(
                    format!(" {} ", text),
                    Style::default().fg(theme.dim),
                ));
            }
        }
        spans.push(Span::styled(
            "  1/2 切换",
            Style::default().fg(theme.border),
        ));
        frame.render_widget(
            Paragraph::new(Line::from(spans))
                .style(Style::default().bg(theme.bg)),
            tab_area,
        );
    }

    let block = Block::default()
        .title(" 会话 ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(border_color))
        .style(Style::default().bg(theme.bg).fg(theme.fg));

    // 过滤后的会话列表（按全局索引）
    let filtered_indices: Vec<usize> = app.conversations
        .iter()
        .enumerate()
        .filter(|(_, c)| app.conv_matches_filter(c))
        .map(|(i, _)| i)
        .collect();

    if filtered_indices.is_empty() {
        let msg = if app.conv_filter == 2 { "暂无公众号消息" } else { "暂无会话" };
        let empty = Paragraph::new(msg)
            .block(block)
            .style(Style::default().fg(theme.dim))
            .alignment(Alignment::Center);
        frame.render_widget(empty, block_area);
        return;
    }

    // inner_width = 边框内可用宽度（indicator 2字符已包含在内）
    let inner_width = block_area.width.saturating_sub(2) as usize;
    let inner_height = block_area.height.saturating_sub(2) as usize;
    // selected 是在过滤视图中的位置下标
    let selected = app.selected_conv_filtered_pos().unwrap_or(0);

    // 获取过滤后的会话列表
    let filtered_convs: Vec<&Conversation> = filtered_indices.iter()
        .map(|&i| &app.conversations[i])
        .collect();

    let pinned_count = filtered_convs.iter().filter(|c| c.is_pinned).count();
    // 每个 item 占 3 行（标题行 + 预览行 + 分隔线）
    let pinned_lines_count = pinned_count * 3;
    let available_for_np = inner_height.saturating_sub(pinned_lines_count);

    // ── 构建每个 item 的 3 行 ────────────────────────────────────────────
    let total_convs = filtered_convs.len();
    let all_item_lines: Vec<[Line; 3]> = filtered_convs
        .iter()
        .enumerate()
        .map(|(i, conv)| {
            let is_selected = i == selected;
            let has_next = i + 1 < total_convs;
            let next_is_pinned = filtered_convs.get(i + 1).map(|c| c.is_pinned).unwrap_or(false);
            make_item_lines(conv, inner_width, theme, is_selected, next_is_pinned, has_next)
        })
        .collect();

    // ── 置顶行（始终显示） ───────────────────────────────────────────────
    let pinned_display: Vec<Line> = all_item_lines[..pinned_count]
        .iter()
        .flat_map(|lines| lines.iter().cloned())
        .collect();

    // ── 非置顶行（可滚动） ───────────────────────────────────────────────
    let non_pinned_lines: Vec<Line> = all_item_lines[pinned_count..]
        .iter()
        .flat_map(|lines| lines.iter().cloned())
        .collect();

    // 计算非置顶区域的滚动偏移，确保选中项可见
    let old_scroll = app.conv_non_pinned_scroll.get();
    let new_scroll = if selected < pinned_count {
        old_scroll
    } else {
        let np_idx = selected - pinned_count;
        let item_top = np_idx * 3;
        let item_bot = item_top + 3;
        if item_top < old_scroll {
            item_top
        } else if item_bot > old_scroll + available_for_np {
            item_bot.saturating_sub(available_for_np)
        } else {
            old_scroll
        }
    };
    let max_np_scroll = non_pinned_lines.len().saturating_sub(available_for_np);
    let clamped_scroll = new_scroll.min(max_np_scroll);
    app.conv_non_pinned_scroll.set(clamped_scroll);

    // ── 合并可见行并渲染 ─────────────────────────────────────────────────
    let np_visible: Vec<Line> = non_pinned_lines
        .into_iter()
        .skip(clamped_scroll)
        .take(available_for_np)
        .collect();

    let mut visible: Vec<Line> = pinned_display;
    visible.extend(np_visible);

    let para = Paragraph::new(Text::from(visible)).block(block);
    frame.render_widget(para, block_area);
}

/// 返回一个 item 的 [标题行, 预览行, 分隔线]
/// inner_width 包含左侧 2 字符的 indicator 区域
fn make_item_lines<'a>(
    conv: &Conversation,
    width: usize,
    theme: &Theme,
    is_selected: bool,
    next_is_pinned: bool,
    has_next: bool,
) -> [Line<'a>; 3] {
    let w = width; // 含 indicator(2) 的总宽度
    let content_w = w.saturating_sub(2); // indicator 之后的可用宽度

    let type_icon = match conv.conv_type.as_str() {
        "official" => "📢",
        _ => "",
    };
    let mute_icon = if conv.is_muted { "🔕" } else { "" };
    let prefix = format!("{}{}", type_icon, mute_icon);
    let prefix_w = UnicodeWidthStr::width(prefix.as_str());

    let name = &conv.display_name;
    let name_w = UnicodeWidthStr::width(name.as_str());

    let time = format_time(&conv.last_message_at);
    let time_w = UnicodeWidthStr::width(time.as_str());
    let badge = if conv.unread_count > 0 && !conv.is_muted {
        format!("[{}]", conv.unread_count)
    } else {
        String::new()
    };
    let badge_w = if badge.is_empty() { 0 } else { badge.len() + 1 };

    let row_bg = if is_selected {
        theme.selected_bg
    } else if conv.is_pinned {
        theme.pinned_bg
    } else {
        theme.bg
    };
    let row_style = Style::default().bg(row_bg);
    let name_color = if conv.is_muted { theme.dim } else { theme.fg };
    let name_style = if conv.unread_count > 0 && !conv.is_muted {
        Style::default().fg(name_color).bg(row_bg).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(name_color).bg(row_bg)
    };

    // ── 标题行 ────────────────────────────────────────────────────────────
    // indicator: "▸ " selected, "  " 普通
    let indicator = if is_selected { "▸ " } else { "  " };
    let indicator_style = Style::default().fg(theme.title).bg(row_bg);

    let right_w = badge_w + time_w;
    let pad = content_w.saturating_sub(prefix_w + name_w + right_w);
    let fill = content_w.saturating_sub(prefix_w + name_w + pad + badge_w + time_w);

    let mut spans: Vec<Span> = vec![
        Span::styled(indicator.to_string(), indicator_style),
    ];
    if !prefix.is_empty() {
        spans.push(Span::styled(
            prefix.to_string(),
            Style::default().fg(Color::Rgb(249, 226, 175)).bg(row_bg),
        ));
    }
    spans.push(Span::styled(name.clone(), name_style));
    spans.push(Span::styled(" ".repeat(pad), row_style));
    if !badge.is_empty() {
        spans.push(Span::styled(
            badge,
            Style::default().fg(theme.unread_badge).bg(row_bg).add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::styled(" ", row_style));
    }
    if !time.is_empty() {
        spans.push(Span::styled(time, Style::default().fg(theme.timestamp).bg(row_bg)));
    }
    if fill > 0 {
        spans.push(Span::styled(" ".repeat(fill), row_style));
    }
    let line1 = Line::from(spans);

    // ── 预览行 ────────────────────────────────────────────────────────────
    let last_msg_clean = clean_last_message(&conv.last_message);
    let preview_style = if conv.is_muted {
        Style::default().fg(theme.dim).bg(row_bg).add_modifier(Modifier::DIM)
    } else {
        Style::default().fg(theme.dim).bg(row_bg)
    };

    // 群聊显示发言者前缀："张三: 内容"
    let line2 = if conv.conv_type == "group" && !conv.last_sender_name.is_empty() {
        let sender_label = if conv.last_is_from_self {
            "我".to_string()
        } else {
            // 只取第一个词（避免昵称过长），最多显示 8 个字符宽
            let name = &conv.last_sender_name;
            let truncated: String = name.chars().take(8).collect();
            if truncated.len() < name.len() { format!("{}..", truncated) } else { truncated }
        };
        let sender_str = format!("{}:", sender_label);
        let sender_w = UnicodeWidthStr::width(sender_str.as_str());
        // 消息内容区宽度要减去发言者前缀
        let msg_w = content_w.saturating_sub(sender_w + 1); // +1 for space
        let preview = truncate_str(&last_msg_clean.replace('\n', " "), msg_w);
        let preview_used = sender_w + 1 + UnicodeWidthStr::width(preview.as_str());
        let preview_fill = content_w.saturating_sub(preview_used);
        Line::from(vec![
            Span::styled("  ", row_style),
            Span::styled(sender_str, Style::default().fg(theme.timestamp).bg(row_bg)),
            Span::styled(" ", row_style),
            Span::styled(preview, preview_style),
            Span::styled(" ".repeat(preview_fill), row_style),
        ])
    } else {
        let preview = truncate_str(&last_msg_clean.replace('\n', " "), content_w);
        let preview_used = UnicodeWidthStr::width(preview.as_str());
        let preview_fill = content_w.saturating_sub(preview_used);
        Line::from(vec![
            Span::styled("  ", row_style),
            Span::styled(preview, preview_style),
            Span::styled(" ".repeat(preview_fill), row_style),
        ])
    };

    // ── 分隔线（最后一项不显示） ─────────────────────────────────────────
    let sep = if has_next {
        let sep_bg = if is_selected {
            theme.bg
        } else if conv.is_pinned && next_is_pinned {
            theme.pinned_bg
        } else {
            theme.bg
        };
        Line::from(Span::styled(
            "─".repeat(w),
            Style::default().fg(theme.border).bg(sep_bg),
        ))
    } else {
        Line::from("")
    };

    [line1, line2, sep]
}

/// 清洗会话最后一条消息的预览文本，去掉原始 XML 内容
fn clean_last_message(s: &str) -> String {
    let trimmed = s.trim_start();
    if trimmed.starts_with('<') || trimmed.starts_with("<?xml") {
        "[媒体消息]".to_string()
    } else {
        s.to_string()
    }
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
