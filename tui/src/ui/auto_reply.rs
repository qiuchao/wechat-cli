use crate::app::App;
use crate::theme::Theme;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph};
use ratatui::Frame;

pub fn render(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let layout = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .split(area);

    render_list(frame, layout[0], app, theme);
    render_help_panel(frame, layout[1], app, theme);
}

fn render_list(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let enabled_count = app.auto_reply_rules.iter().filter(|r| r.enabled).count();
    let title = format!(" 自动回复规则 ({}/{} 启用) ", enabled_count, app.auto_reply_rules.len());

    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.title))
        .style(Style::default().bg(theme.bg).fg(theme.fg));

    if app.auto_reply_rules.is_empty() {
        let hint = vec![
            Line::from(""),
            Line::from(Span::styled("暂无规则", Style::default().fg(theme.dim))),
            Line::from(""),
            Line::from(Span::styled(
                "用法: /autoreply add <关键词> <回复>",
                Style::default().fg(theme.dim),
            )),
            Line::from(Span::styled(
                "例如: /autoreply add 你好 你好，请稍等",
                Style::default().fg(theme.dim),
            )),
        ];
        frame.render_widget(
            Paragraph::new(hint).block(block).alignment(Alignment::Center),
            area,
        );
        return;
    }

    let inner_w = area.width.saturating_sub(6) as usize;
    let items: Vec<ListItem> = app
        .auto_reply_rules
        .iter()
        .map(|r| {
            let (toggle_icon, toggle_color) = if r.enabled {
                ("● 启用", Color::Rgb(166, 227, 161))
            } else {
                ("○ 禁用", Color::Rgb(108, 112, 134))
            };

            let pattern_w = inner_w / 3;
            let pattern: String = r.pattern.chars().take(pattern_w).collect();
            let reply: String = r.reply.chars().take(inner_w.saturating_sub(pattern_w + 8)).collect();

            let line1 = Line::from(vec![
                Span::styled(
                    format!(" {} ", toggle_icon),
                    Style::default().fg(toggle_color).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("#{} ", r.id),
                    Style::default().fg(theme.dim),
                ),
                Span::styled(
                    pattern,
                    Style::default().fg(theme.title).add_modifier(Modifier::BOLD),
                ),
                Span::styled(" → ", Style::default().fg(theme.dim)),
                Span::styled(reply, Style::default().fg(theme.fg)),
            ]);
            let line2 = Line::from(Span::styled(
                format!("   匹配方式: {}", r.match_type),
                Style::default().fg(theme.dim),
            ));
            ListItem::new(ratatui::text::Text::from(vec![line1, line2]))
        })
        .collect();

    let list = List::new(items)
        .block(block)
        .highlight_style(Style::default().bg(theme.selected_bg).add_modifier(Modifier::BOLD))
        .highlight_symbol("▸ ");

    let mut state = ListState::default();
    state.select(Some(app.auto_reply_selected));
    frame.render_stateful_widget(list, area, &mut state);
}

fn render_help_panel(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let selected = app.auto_reply_rules.get(app.auto_reply_selected);

    let block = Block::default()
        .title(" 操作说明 ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.bg).fg(theme.fg));

    let mut lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            "  快捷键",
            Style::default().fg(theme.title).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled("  Space/Enter  启用/禁用规则", Style::default().fg(theme.fg))),
        Line::from(Span::styled("  d            删除选中规则", Style::default().fg(theme.fg))),
        Line::from(Span::styled("  Esc          返回", Style::default().fg(theme.fg))),
        Line::from(""),
        Line::from(Span::styled(
            "  命令",
            Style::default().fg(theme.title).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled("  /autoreply add", Style::default().fg(theme.dim))),
        Line::from(Span::styled("    <关键词> <回复内容>", Style::default().fg(theme.fg))),
        Line::from(""),
        Line::from(Span::styled("  /autoreply del <id>", Style::default().fg(theme.fg))),
        Line::from(""),
    ];

    if let Some(r) = selected {
        lines.push(Line::from(Span::styled(
            "  当前规则",
            Style::default().fg(theme.title).add_modifier(Modifier::BOLD),
        )));
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled("  关键词: ", Style::default().fg(theme.dim)),
            Span::styled(r.pattern.clone(), Style::default().fg(theme.fg).add_modifier(Modifier::BOLD)),
        ]));
        lines.push(Line::from(vec![
            Span::styled("  回复:  ", Style::default().fg(theme.dim)),
            Span::styled(r.reply.clone(), Style::default().fg(theme.fg)),
        ]));
        lines.push(Line::from(vec![
            Span::styled("  状态:  ", Style::default().fg(theme.dim)),
            if r.enabled {
                Span::styled("启用", Style::default().fg(Color::Rgb(166, 227, 161)).add_modifier(Modifier::BOLD))
            } else {
                Span::styled("禁用", Style::default().fg(Color::Rgb(108, 112, 134)))
            },
        ]));
    }

    frame.render_widget(Paragraph::new(lines).block(block), area);
}
