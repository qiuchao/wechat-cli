use crate::app::{format_time, App, InputMode, Message, ViewMode};
use crate::theme::Theme;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::Frame;
use unicode_width::UnicodeWidthStr;

pub fn render(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    if app.current_conversation_id.is_none() {
        render_empty(frame, area, theme);
        return;
    }

    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(0), Constraint::Length(3)])
        .split(area);

    render_messages(frame, layout[0], app, theme);
    render_input(frame, layout[1], app, theme);
}

fn render_empty(frame: &mut Frame, area: Rect, theme: &Theme) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.bg));

    let text = Paragraph::new("← 选择一个会话开始聊天")
        .block(block)
        .style(Style::default().fg(theme.dim))
        .alignment(Alignment::Center);

    frame.render_widget(text, area);
}

fn render_messages(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let block = Block::default()
        .title(format!(" {} ", app.current_conversation_name))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border))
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

    let all_lines = build_message_lines(&app.messages, theme, inner_width);
    let total = all_lines.len();

    let scroll = app.message_scroll.min(total.saturating_sub(inner_height));
    let end = total.saturating_sub(scroll);
    let start = end.saturating_sub(inner_height);

    let visible: Vec<Line> = all_lines.into_iter().skip(start).take(end - start).collect();

    let paragraph = Paragraph::new(Text::from(visible)).block(block);
    frame.render_widget(paragraph, area);
}

fn render_input(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let is_editing = app.view_mode == ViewMode::Chat && app.input_mode == InputMode::Editing;

    let border_color = if is_editing {
        theme.title
    } else {
        theme.border
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(border_color))
        .style(Style::default().bg(theme.input_bg));

    let display = if app.input.is_empty() && !is_editing {
        Span::styled(
            "输入消息... (i 或 Enter 开始输入)",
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

fn build_message_lines<'a>(
    messages: &[Message],
    theme: &Theme,
    width: u16,
) -> Vec<Line<'a>> {
    let mut lines = Vec::new();
    let w = width as usize;

    for msg in messages {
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

        lines.push(Line::from(vec![
            Span::styled(
                name,
                Style::default()
                    .fg(name_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" ".repeat(pad)),
            Span::styled(time, Style::default().fg(theme.timestamp)),
        ]));

        if msg.content.is_empty() {
            let type_hint = match msg.msg_type.as_str() {
                "image" => "[图片]",
                "video" => "[视频]",
                "voice" => "[语音]",
                "file" => "[文件]",
                "sticker" => "[表情]",
                _ => "[消息]",
            };
            lines.push(Line::from(Span::styled(
                type_hint.to_string(),
                Style::default().fg(theme.dim),
            )));
        } else {
            let content_style = Style::default().fg(theme.fg);
            for text_line in msg.content.lines() {
                lines.push(Line::from(Span::styled(
                    text_line.to_string(),
                    content_style,
                )));
            }
        }

        lines.push(Line::from(""));
    }

    lines
}
