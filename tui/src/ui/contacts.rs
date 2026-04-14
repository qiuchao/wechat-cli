use crate::app::{App, Contact, ContactFocus};
use crate::theme::Theme;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph};
use ratatui::Frame;
use unicode_width::UnicodeWidthStr;

pub fn render(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let layout = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(30), Constraint::Percentage(70)])
        .split(area);

    render_contact_list(frame, layout[0], app, theme);
    render_contact_detail(frame, layout[1], app, theme);

    if app.show_group_members {
        render_group_members_popup(frame, area, app, theme);
    }
}

fn render_group_members_popup(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let pop_w = area.width.min(50);
    let pop_h = area.height.saturating_sub(6).min(30);
    let pop_x = area.x + (area.width.saturating_sub(pop_w)) / 2;
    let pop_y = area.y + (area.height.saturating_sub(pop_h)) / 2;
    let pop_area = Rect::new(pop_x, pop_y, pop_w, pop_h);

    frame.render_widget(Clear, pop_area);

    let title = format!(" 群成员 ({}) ", app.group_member_list.len());
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.title))
        .style(Style::default().bg(theme.bg).fg(theme.fg));

    let inner = block.inner(pop_area);
    frame.render_widget(block, pop_area);

    let visible_h = inner.height as usize;
    let start = app.group_member_scroll;
    let end = (start + visible_h).min(app.group_member_list.len());
    let items: Vec<ListItem> = app.group_member_list[start..end]
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let display = if !m.remark_name.is_empty() {
                format!("  {}（{}）", m.remark_name, m.nickname)
            } else {
                format!("  {}", m.nickname)
            };
            let style = if i + start == app.group_member_scroll {
                Style::default().fg(theme.selected_bg).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.fg)
            };
            ListItem::new(Line::from(Span::styled(display, style)))
        })
        .collect();

    let list = List::new(items);
    frame.render_widget(list, inner);

    // 底部提示
    if inner.height > 1 {
        let hint_area = Rect::new(inner.x, inner.y + inner.height - 1, inner.width, 1);
        frame.render_widget(
            Paragraph::new(Span::styled(
                " j/k 滚动  Esc 关闭",
                Style::default().fg(Color::DarkGray),
            )),
            hint_area,
        );
    }
}

fn render_contact_list(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let focused = app.contact_focus == ContactFocus::List;
    let border_color = if focused { theme.title } else { theme.border };

    let type_label = match app.contact_type_filter.as_str() {
        "friend" => "好友",
        "group" => "群聊",
        "official" => "公众号",
        _ => "全部",
    };
    let title = if app.contact_filter.is_empty() {
        format!(" {} ({}) ", type_label, app.contact_filtered.len())
    } else {
        format!(" {} ({}) 🔍{} ", type_label, app.contact_filtered.len(), app.contact_filter)
    };

    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(border_color))
        .style(Style::default().bg(theme.bg).fg(theme.fg));

    if app.contacts.is_empty() {
        frame.render_widget(
            Paragraph::new("暂无好友")
                .block(block)
                .style(Style::default().fg(theme.dim))
                .alignment(Alignment::Center),
            area,
        );
        return;
    }

    let inner = block.inner(area);
    let reserve_hint = focused && inner.height > 1;
    let list_h = if reserve_hint {
        inner.height.saturating_sub(1)
    } else {
        inner.height
    };
    let list_area = Rect {
        x: inner.x,
        y: inner.y,
        width: inner.width,
        height: list_h.max(1),
    };
    let inner_width = list_area.width.saturating_sub(2).max(1) as usize;

    let items: Vec<ListItem> = app
        .contact_filtered
        .iter()
        .map(|&idx| {
            let c = &app.contacts[idx];
            make_contact_item(c, inner_width, theme)
        })
        .collect();

    if items.is_empty() {
        frame.render_widget(
            Paragraph::new("没有匹配的好友")
                .block(block)
                .style(Style::default().fg(theme.dim))
                .alignment(Alignment::Center),
            area,
        );
        return;
    }

    let list = List::new(items)
        .highlight_style(Style::default().bg(theme.selected_bg))
        .highlight_symbol("▸ ");

    let mut state = ListState::default();
    state.select(Some(app.contact_selected));

    frame.render_widget(block, area);
    frame.render_stateful_widget(list, list_area, &mut state);

    if reserve_hint {
        let hint_area = Rect {
            x: inner.x,
            y: inner.y + list_h,
            width: inner.width,
            height: 1,
        };
        let hint = if app.contact_filter.is_empty() {
            " 输入字母快速筛选...".to_string()
        } else {
            format!(" 筛选: {}█", app.contact_filter)
        };
        let fill_w = hint_area.width as usize;
        let hint_w = UnicodeWidthStr::width(hint.as_str());
        let pad = fill_w.saturating_sub(hint_w);
        let line = Line::from(vec![
            Span::styled(
                hint,
                Style::default().fg(theme.dim).bg(theme.bg),
            ),
            Span::styled(
                " ".repeat(pad),
                Style::default().bg(theme.bg),
            ),
        ]);
        frame.render_widget(
            Paragraph::new(line).style(Style::default().bg(theme.bg)),
            hint_area,
        );
    }
}

fn make_contact_item(c: &Contact, width: usize, theme: &Theme) -> ListItem<'static> {
    let display_name = if !c.remark_name.is_empty() {
        c.remark_name.clone()
    } else {
        c.nickname.clone()
    };
    let name_w = UnicodeWidthStr::width(display_name.as_str());

    let type_badge = match c.contact_type.as_str() {
        "group" => " [群]",
        _ => "",
    };
    let right = type_badge;
    let pad = width.saturating_sub(name_w + right.len());

    let line = Line::from(vec![
        Span::styled(
            display_name,
            Style::default().fg(theme.fg).add_modifier(Modifier::BOLD),
        ),
        Span::raw(" ".repeat(pad)),
        Span::styled(right.to_string(), Style::default().fg(theme.dim)),
    ]);

    ListItem::new(Text::from(vec![line]))
}

fn render_contact_detail(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let focused = app.contact_focus == ContactFocus::Detail;
    let border_color = if focused { theme.title } else { theme.border };

    let contact = match app.selected_contact() {
        Some(c) => c,
        None => {
            let block = Block::default()
                .title(" 好友详情 ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(border_color))
                .style(Style::default().bg(theme.bg));
            frame.render_widget(
                Paragraph::new("← 选择好友查看详情")
                    .block(block)
                    .style(Style::default().fg(theme.dim))
                    .alignment(Alignment::Center),
                area,
            );
            return;
        }
    };

    let block = Block::default()
        .title(" 好友详情 ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(border_color))
        .style(Style::default().bg(theme.bg).fg(theme.fg));

    // 内容区域
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.height < 3 {
        return;
    }

    // 备注编辑模式：底部显示输入行，信息区让出 1 行
    if let Some(ref remark_input) = app.editing_remark {
        let info_area = Rect { height: inner.height.saturating_sub(1), ..inner };
        let input_area = Rect {
            y: inner.y + inner.height.saturating_sub(1),
            height: 1,
            ..inner
        };
        render_contact_info(frame, info_area, contact, theme);
        let line = Line::from(vec![
            Span::styled(" 备注: ", Style::default().fg(theme.title).add_modifier(Modifier::BOLD)),
            Span::styled(remark_input.clone(), Style::default().fg(theme.fg)),
            Span::styled("█", Style::default().fg(theme.title)),
            Span::styled("  Enter 保存  Esc 取消", Style::default().fg(theme.dim)),
        ]);
        frame.render_widget(Paragraph::new(line).style(Style::default().bg(theme.selected_bg)), input_area);
        return;
    }

    render_contact_info(frame, inner, contact, theme);
}

fn render_contact_info(frame: &mut Frame, area: Rect, c: &Contact, theme: &Theme) {
    let display_name = if !c.remark_name.is_empty() {
        c.remark_name.clone()
    } else if !c.nickname.is_empty() {
        c.nickname.clone()
    } else {
        c.username.clone()
    };

    let sex_label = match c.sex {
        1 => "♂ 男",
        2 => "♀ 女",
        _ => "",
    };
    let type_label = match c.contact_type.as_str() {
        "group" => "群组",
        "official" => "公众号",
        _ => "好友",
    };
    let star_label = if c.star { " ★ 星标好友" } else { "" };

    let mut header_spans = vec![
        Span::styled(
            format!("  {}", display_name),
            Style::default().fg(theme.title).add_modifier(Modifier::BOLD),
        ),
    ];
    if !star_label.is_empty() {
        header_spans.push(Span::styled(
            star_label.to_string(),
            Style::default().fg(Color::Rgb(249, 226, 175)).add_modifier(Modifier::BOLD),
        ));
    }

    let mut lines = vec![
        Line::from(""),
        Line::from(header_spans),
        Line::from(""),
    ];

    let field_style = Style::default().fg(theme.dim);
    let value_style = Style::default().fg(theme.fg);

    // 所有标签中最宽的显示宽度（微信号=6列），用于右对齐
    const LABEL_COLS: usize = 6;

    // 生成右对齐标签 span：左侧固定 2 空格缩进 + 填充空格 + 标签 + 右侧 2 空格
    let label_span = |label: &str| -> Span<'static> {
        let lw = UnicodeWidthStr::width(label);
        let pad = LABEL_COLS.saturating_sub(lw);
        Span::styled(
            format!("  {}{label}  ", " ".repeat(pad)),
            field_style,
        )
    };
    // 签名/更新 等无值字段的标签缩进（与有值字段对齐）
    let indent = format!("  {}  ", " ".repeat(LABEL_COLS));

    macro_rules! field_line {
        ($label:expr, $val:expr) => {
            if !$val.is_empty() {
                lines.push(Line::from(vec![
                    label_span($label),
                    Span::styled($val.to_string(), value_style),
                ]));
            }
        };
    }

    field_line!("昵称", &c.nickname);
    if c.remark_name != c.nickname && !c.remark_name.is_empty() {
        field_line!("备注", &c.remark_name);
    }
    field_line!("微信号", &c.username);
    if !sex_label.is_empty() {
        lines.push(Line::from(vec![
            label_span("性别"),
            Span::styled(sex_label.to_string(), value_style),
        ]));
    }
    // 地区
    let region = [c.country.as_str(), c.province.as_str(), c.city.as_str()]
        .iter()
        .filter(|s| !s.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(" ");
    if !region.is_empty() {
        field_line!("地区", &region);
    }
    lines.push(Line::from(vec![
        label_span("类型"),
        Span::styled(type_label.to_string(), value_style),
    ]));
    if !c.signature.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            label_span("签名"),
        ]));
        for sig_line in c.signature.lines() {
            lines.push(Line::from(vec![
                Span::styled(indent.clone(), field_style),
                Span::styled(sig_line.to_string(), Style::default().fg(theme.fg).add_modifier(Modifier::ITALIC)),
            ]));
        }
    }
    if !c.updated_at.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            label_span("更新"),
            Span::styled(c.updated_at.chars().take(16).collect::<String>(), Style::default().fg(theme.dim)),
        ]));
    }

    frame.render_widget(Paragraph::new(Text::from(lines)), area);
}

