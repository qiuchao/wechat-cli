use crate::app::{App, FriendRequest};
use crate::theme::Theme;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph};
use ratatui::Frame;

pub fn render(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let layout = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(40), Constraint::Percentage(60)])
        .split(area);

    render_list(frame, layout[0], app, theme);
    render_detail(frame, layout[1], app, theme);
}

fn render_list(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let pending = app.friend_requests.iter().filter(|r| r.status == "pending").count();
    let title = if pending > 0 {
        format!(" 好友请求 ({} 待处理) ", pending)
    } else {
        " 好友请求 ".to_string()
    };

    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.title))
        .style(Style::default().bg(theme.bg).fg(theme.fg));

    if app.friend_requests.is_empty() {
        frame.render_widget(
            Paragraph::new("暂无好友请求")
                .block(block)
                .style(Style::default().fg(theme.dim))
                .alignment(Alignment::Center),
            area,
        );
        return;
    }

    let selected = app.friend_request_selected;
    let reqs = &app.friend_requests;
    let total_reqs = reqs.len();
    let inner_width = area.width.saturating_sub(4) as usize;
    let items: Vec<ListItem> = reqs
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let is_selected = i == selected;
            let has_next = i + 1 < total_reqs;
            make_request_item(r, theme, inner_width, is_selected, has_next)
        })
        .collect();

    let list = List::new(items)
        .block(block)
        .highlight_style(Style::default())
        .highlight_symbol("▸ ");

    let mut state = ListState::default();
    state.select(Some(app.friend_request_selected));
    frame.render_stateful_widget(list, area, &mut state);
}

fn make_request_item<'a>(
    req: &FriendRequest,
    theme: &Theme,
    width: usize,
    is_selected: bool,
    has_next: bool,
) -> ListItem<'a> {
    let (status_icon, status_color) = match req.status.as_str() {
        "agreed" => ("✓", Color::Rgb(166, 227, 161)),
        "rejected" => ("✗", Color::Rgb(243, 139, 168)),
        _ => ("?", Color::Rgb(249, 226, 175)),
    };

    let row_bg = if is_selected { theme.selected_bg } else { theme.bg };

    let line1 = Line::from(vec![
        Span::styled(
            format!(" {} ", status_icon),
            Style::default().fg(status_color).bg(row_bg).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            req.from_name.clone(),
            Style::default().fg(theme.fg).bg(row_bg).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            " ".repeat(width.saturating_sub(4 + req.from_name.chars().count())),
            Style::default().bg(row_bg),
        ),
    ]);
    let hello = if req.hello_msg.is_empty() {
        "（无验证消息）".to_string()
    } else {
        req.hello_msg.chars().take(25).collect::<String>()
    };
    let hello_text = format!("   {}", hello);
    let hello_fill = width.saturating_sub(hello_text.chars().count());
    let line2 = Line::from(vec![
        Span::styled(hello_text, Style::default().fg(theme.dim).bg(row_bg)),
        Span::styled(" ".repeat(hello_fill), Style::default().bg(row_bg)),
    ]);

    let sep = if has_next {
        let sep_bg = if is_selected { theme.bg } else { theme.bg };
        Line::from(Span::styled(
            "─".repeat(width),
            Style::default().fg(theme.border).bg(sep_bg),
        ))
    } else {
        Line::from("")
    };

    ListItem::new(Text::from(vec![line1, line2, sep]))
}

fn render_detail(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let block = Block::default()
        .title(" 详情 ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.bg).fg(theme.fg));

    let Some(req) = app.selected_friend_request() else {
        frame.render_widget(
            Paragraph::new("← 选择一条请求").block(block).style(Style::default().fg(theme.dim)).alignment(Alignment::Center),
            area,
        );
        return;
    };

    let (status_text, status_color) = match req.status.as_str() {
        "agreed" => ("已同意", Color::Rgb(166, 227, 161)),
        "rejected" => ("已拒绝", Color::Rgb(243, 139, 168)),
        _ => ("待处理", Color::Rgb(249, 226, 175)),
    };

    let mut lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled("  昵称  ", Style::default().fg(theme.dim)),
            Span::styled(req.from_name.clone(), Style::default().fg(theme.fg).add_modifier(Modifier::BOLD)),
        ]),
        Line::from(vec![
            Span::styled("  微信号 ", Style::default().fg(theme.dim)),
            Span::styled(req.from_id.clone(), Style::default().fg(theme.fg)),
        ]),
        Line::from(vec![
            Span::styled("  状态  ", Style::default().fg(theme.dim)),
            Span::styled(status_text, Style::default().fg(status_color).add_modifier(Modifier::BOLD)),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::styled("  验证消息 ", Style::default().fg(theme.dim)),
        ]),
        Line::from(Span::styled(
            format!("  {}", if req.hello_msg.is_empty() { "（无）".to_string() } else { req.hello_msg.clone() }),
            Style::default().fg(theme.fg),
        )),
    ];

    if req.status == "pending" {
        lines.push(Line::from(""));
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled(
                "  [a] 同意  ",
                Style::default().fg(Color::Rgb(166, 227, 161)).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "[d] 拒绝",
                Style::default().fg(Color::Rgb(243, 139, 168)).add_modifier(Modifier::BOLD),
            ),
        ]));
    }

    frame.render_widget(Paragraph::new(lines).block(block), area);
}
