use crate::app::{format_time, App, FocusPane, InputMode, Message, MessageAction, ViewMode};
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

    // 有引用时需要多一行显示引用 banner
    let reply_height: u16 = if app.reply_to.is_some() { 2 } else { 0 };

    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(0),
            Constraint::Length(reply_height),
            Constraint::Length(3),
        ])
        .split(area);

    render_messages(frame, layout[0], app, theme, border_color);

    if app.reply_to.is_some() {
        render_reply_banner(frame, layout[1], app, theme);
    }

    render_input(frame, layout[2], app, theme, border_color);

    // 操作菜单弹窗（最上层渲染）
    if matches!(app.message_action, MessageAction::Menu(_)) {
        render_action_menu(frame, area, app, theme);
    }
}

fn render_empty(frame: &mut Frame, area: Rect, theme: &Theme) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.bg));

    let text = Paragraph::new("← 选择一个会话开始聊天\nTab 切换焦点面板")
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

    let all_lines = build_message_lines(&app.messages, app.selected_message, theme, inner_width);
    let total = all_lines.len();

    let scroll = app.message_scroll.min(total.saturating_sub(inner_height));
    let end = total.saturating_sub(scroll);
    let start = end.saturating_sub(inner_height);

    let visible: Vec<Line> = all_lines.into_iter().skip(start).take(end - start).collect();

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
            Span::styled(" 引用 ", Style::default().fg(theme.title).add_modifier(Modifier::BOLD)),
            Span::styled(
                format!("{}: {}", name, preview),
                Style::default().fg(theme.dim),
            ),
            Span::styled("  Esc 取消", Style::default().fg(theme.dim)),
        ]);
        frame.render_widget(
            Paragraph::new(line)
                .style(Style::default().bg(theme.selected_bg)),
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

    let display = if app.input.is_empty() && !is_editing {
        Span::styled(
            "i / Enter 输入  Tab 切换面板",
            Style::default().fg(theme.dim),
        )
    } else {
        Span::styled(app.input.clone(), Style::default().fg(theme.input_fg))
    };

    let paragraph = Paragraph::new(Line::from(display)).block(block);
    frame.render_widget(paragraph, area);

    if is_editing {
        let x = area.x + 1 + app.visual_cursor_position() as u16;
        let y = area.y + 1;
        frame.set_cursor_position((x, y));
    }
}

fn render_action_menu(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let items = app.menu_items();
    let selected = app.menu_selection().unwrap_or(0);

    let menu_width = 16u16;
    let menu_height = items.len() as u16 + 2;

    // 定位在右下角附近
    let x = area.x + area.width.saturating_sub(menu_width + 2);
    let y = area.y + area.height.saturating_sub(menu_height + 5);
    let popup = Rect {
        x,
        y,
        width: menu_width,
        height: menu_height,
    };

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

fn build_message_lines<'a>(
    messages: &[Message],
    selected_message: Option<usize>,
    theme: &Theme,
    width: u16,
) -> Vec<Line<'a>> {
    let mut lines = Vec::new();
    let w = width as usize;

    for (idx, msg) in messages.iter().enumerate() {
        let is_selected = selected_message == Some(idx);

        let name = if msg.is_from_self {
            "我".to_string()
        } else {
            msg.sender_name.clone()
        };
        let time = format_time(&msg.created_at);
        let name_w = UnicodeWidthStr::width(name.as_str());
        let time_w = time.len();
        let pad = w.saturating_sub(name_w + time_w + 1);

        let name_color = if msg.is_from_self {
            theme.title
        } else {
            Color::Rgb(166, 227, 161)
        };

        let header_bg = if is_selected {
            theme.selected_bg
        } else {
            theme.bg
        };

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
            Span::styled(
                " ".repeat(pad.saturating_sub(2)),
                Style::default().bg(header_bg),
            ),
            Span::styled(time, Style::default().fg(theme.timestamp).bg(header_bg)),
        ]));

        let content_bg = if is_selected {
            theme.selected_bg
        } else {
            theme.bg
        };

        if msg.is_revoked {
            lines.push(Line::from(Span::styled(
                "  [消息已撤回]".to_string(),
                Style::default().fg(theme.dim).bg(content_bg).add_modifier(Modifier::ITALIC),
            )));
        } else if msg.content.is_empty() {
            let type_hint = match msg.msg_type.as_str() {
                "image" => "  [图片]",
                "video" => "  [视频]",
                "voice" => "  [语音]",
                "file"  => "  [文件]",
                "sticker" => "  [表情]",
                _ => "  [消息]",
            };
            lines.push(Line::from(Span::styled(
                type_hint.to_string(),
                Style::default().fg(theme.dim).bg(content_bg),
            )));
        } else {
            let content_style = Style::default().fg(theme.fg).bg(content_bg);
            for text_line in msg.content.lines() {
                lines.push(Line::from(Span::styled(
                    format!("  {}", text_line),
                    content_style,
                )));
            }
        }

        lines.push(Line::from(""));
    }

    lines
}
