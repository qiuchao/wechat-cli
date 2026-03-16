mod chat;
mod conversations;

use crate::app::{App, FocusPane, InputMode, MessageAction, ViewMode};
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
    let hints = match (&app.view_mode, &app.input_mode, &app.focus_pane, &app.message_action) {
        (ViewMode::Conversations, _, _, _) =>
            "? 帮助 │ j/k 导航 │ Enter 打开 │ q 退出",
        (ViewMode::Chat, InputMode::Normal, FocusPane::ConversationList, _) =>
            "Tab 切换面板 │ j/k 导航 │ Enter 打开 │ Esc 返回",
        (ViewMode::Chat, InputMode::Normal, FocusPane::MessageList, MessageAction::None)
            if app.selected_message.is_some() =>
            "Tab 切换面板 │ j/k 选消息 │ Enter 操作菜单 │ Esc 取消选中",
        (ViewMode::Chat, InputMode::Normal, FocusPane::MessageList, MessageAction::Menu(_)) =>
            "j/k 移动 │ Enter 确认 │ Esc 关闭菜单",
        (ViewMode::Chat, InputMode::Normal, FocusPane::MessageList, _) =>
            "Tab 切换面板 │ j/k 选消息 │ i/Enter 输入 │ Esc 返回",
        (ViewMode::Chat, InputMode::Editing, _, _) =>
            "Enter 发送 │ Esc 取消 │ Ctrl+U 清空",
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
            Style::default().fg(theme.title).add_modifier(Modifier::BOLD),
        )),
        Line::from("  j / ↓       下一个会话"),
        Line::from("  k / ↑       上一个会话"),
        Line::from("  Enter       打开会话"),
        Line::from("  q / Ctrl+C  退出程序"),
        Line::from(""),
        Line::from(Span::styled(
            "消息列表（Tab 切换焦点）",
            Style::default().fg(theme.title).add_modifier(Modifier::BOLD),
        )),
        Line::from("  Tab         切换到消息列表/会话列表"),
        Line::from("  j / ↓       选中下一条消息"),
        Line::from("  k / ↑       选中上一条消息"),
        Line::from("  PageUp/Down 整页滚动"),
        Line::from("  Enter       打开操作菜单"),
        Line::from("  Esc         取消选中 / 返回"),
        Line::from(""),
        Line::from(Span::styled(
            "操作菜单",
            Style::default().fg(theme.title).add_modifier(Modifier::BOLD),
        )),
        Line::from("  引用回复    进入输入并引用选中消息"),
        Line::from("  撤回消息    撤回自己发出的消息"),
        Line::from(""),
        Line::from(Span::styled(
            "输入模式",
            Style::default().fg(theme.title).add_modifier(Modifier::BOLD),
        )),
        Line::from("  i / Enter   开始输入"),
        Line::from("  Enter       发送消息"),
        Line::from("  Esc         取消（清除引用）"),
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
