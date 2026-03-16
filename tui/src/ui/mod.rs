mod chat;
mod conversations;

use crate::app::{App, InputMode, ViewMode};
use crate::theme::Theme;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};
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

    conversations::render(frame, content[0], app, theme);
    chat::render(frame, content[1], app, theme);

    render_status_bar(frame, outer[2], app, theme);

    if app.show_help {
        render_help(frame, area, theme);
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

    let line = Line::from(vec![
        Span::styled(
            " WeChat TUI ",
            Style::default()
                .fg(theme.title)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("│ ", Style::default().fg(theme.border)),
        Span::styled(
            format!("{} ", status_icon),
            Style::default().fg(status_color),
        ),
        Span::styled(account_label.to_string(), Style::default().fg(theme.fg)),
    ]);

    frame.render_widget(
        Paragraph::new(line).style(Style::default().bg(theme.bg)),
        area,
    );
}

fn render_status_bar(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let hints = match (&app.view_mode, &app.input_mode) {
        (ViewMode::Conversations, _) => "? 帮助 │ j/k 导航 │ Enter 打开 │ q 退出",
        (ViewMode::Chat, InputMode::Normal) => "? 帮助 │ i 输入 │ j/k 滚动 │ Esc 返回",
        (ViewMode::Chat, InputMode::Editing) => "Enter 发送 │ Esc 取消 │ Ctrl+U 清空",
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

fn render_help(frame: &mut Frame, area: Rect, theme: &Theme) {
    let help_text = vec![
        Line::from(Span::styled(
            "会话列表",
            Style::default()
                .fg(theme.title)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from("  j / ↓       下一个会话"),
        Line::from("  k / ↑       上一个会话"),
        Line::from("  Enter       打开会话"),
        Line::from("  q / Ctrl+C  退出程序"),
        Line::from(""),
        Line::from(Span::styled(
            "聊天界面",
            Style::default()
                .fg(theme.title)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from("  i / Enter   开始输入"),
        Line::from("  k / ↑       向上滚动消息"),
        Line::from("  j / ↓       向下滚动消息"),
        Line::from("  Esc / q     返回会话列表"),
        Line::from(""),
        Line::from(Span::styled(
            "输入模式",
            Style::default()
                .fg(theme.title)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from("  Enter       发送消息"),
        Line::from("  Esc         取消输入"),
        Line::from("  Ctrl+U      清空输入"),
        Line::from("  ← / →       移动光标"),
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

    let popup = centered_rect(50, 70, area);
    frame.render_widget(Clear, popup);
    frame.render_widget(paragraph, popup);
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
