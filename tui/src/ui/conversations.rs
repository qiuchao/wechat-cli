use crate::app::{format_time, App, Conversation, FocusPane, ViewMode};
use crate::theme::Theme;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph};
use ratatui::Frame;
use unicode_width::UnicodeWidthStr;

pub fn render(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let focused = app.view_mode == ViewMode::Chat
        && app.focus_pane == FocusPane::ConversationList;
    let border_color = if focused { theme.title } else { theme.border };

    let block = Block::default()
        .title(" 会话 ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(border_color))
        .style(Style::default().bg(theme.bg).fg(theme.fg));

    if app.conversations.is_empty() {
        let empty = Paragraph::new("暂无会话")
            .block(block)
            .style(Style::default().fg(theme.dim))
            .alignment(Alignment::Center);
        frame.render_widget(empty, area);
        return;
    }

    let inner_width = area.width.saturating_sub(4);
    let items: Vec<ListItem> = app
        .conversations
        .iter()
        .map(|conv| make_item(conv, inner_width, theme))
        .collect();

    let list = List::new(items)
        .block(block)
        .highlight_style(Style::default().bg(theme.selected_bg))
        .highlight_symbol("▸ ");

    let mut state = ListState::default();
    state.select(Some(app.selected_conversation));

    frame.render_stateful_widget(list, area, &mut state);
}

fn make_item<'a>(conv: &Conversation, width: u16, theme: &Theme) -> ListItem<'a> {
    let w = width as usize;

    // 置顶/静音图标
    let prefix = match (conv.is_pinned, conv.is_muted) {
        (true, true)  => "📌🔕",
        (true, false) => "📌",
        (false, true) => "🔕",
        (false, false) => "",
    };
    let prefix_w = if prefix.is_empty() { 0 } else { 2 };

    let name = &conv.display_name;
    let name_w = UnicodeWidthStr::width(name.as_str());

    let time = format_time(&conv.last_message_at);
    let badge = if conv.unread_count > 0 && !conv.is_muted {
        format!("[{}]", conv.unread_count)
    } else {
        String::new()
    };

    let right_w = badge.len() + if badge.is_empty() { 0 } else { 1 } + time.len();
    let pad = w.saturating_sub(prefix_w + name_w + right_w);

    let name_color = if conv.is_muted { theme.dim } else { theme.fg };
    let name_style = if conv.unread_count > 0 && !conv.is_muted {
        Style::default().fg(name_color).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(name_color)
    };

    let mut spans = vec![];
    if !prefix.is_empty() {
        spans.push(Span::styled(
            prefix.to_string(),
            Style::default().fg(Color::Rgb(249, 226, 175)),
        ));
    }
    spans.push(Span::styled(name.clone(), name_style));
    spans.push(Span::raw(" ".repeat(pad)));

    if conv.unread_count > 0 && !conv.is_muted {
        spans.push(Span::styled(
            badge,
            Style::default().fg(theme.unread_badge).add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::raw(" "));
    }
    if !time.is_empty() {
        spans.push(Span::styled(time, Style::default().fg(theme.timestamp)));
    }

    let line1 = Line::from(spans);

    let preview = truncate_str(&conv.last_message.replace('\n', " "), w);
    let preview_style = if conv.is_muted {
        Style::default().fg(theme.dim).add_modifier(ratatui::style::Modifier::DIM)
    } else {
        Style::default().fg(theme.dim)
    };
    let line2 = Line::from(Span::styled(preview, preview_style));

    ListItem::new(Text::from(vec![line1, line2]))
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
